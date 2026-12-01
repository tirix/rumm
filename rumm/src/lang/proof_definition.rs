use crate::lang::TacticsExpression;
use crate::context::{Context, RunOptions, TraceSink};
use crate::error::Result;
use crate::lang::TacticsDict;
use crate::lang::{instantiate, Db, Display, Instance, Subst, Term};
use crate::parser::{Parse, Parser};
use crate::tactics::TacticsError;
use core::fmt::Formatter;
use std::collections::BTreeSet;
use metamath_rs::formula::{Substitutions, TypeCode};
use metamath_rs::proof::ProofTreeArray;
use metamath_rs::Label;

#[derive(Clone)]
/// One step in a proof. The work variables its results hold are bound by the `Subst` the
/// tactics returned along with it (see `ProofStep::instantiate`).
pub enum ProofStep {
    Apply {
        apply: Label,
        apply_on: Box<[ProofStep]>,
        result: Term,
        /// The instance of the cited statement: the term of each of its `$f`.
        substitutions: Box<Instance>,
    },
    Hyp {
        label: Label,
        result: Term,
    },
    /// A goal left open (stepwise mode, or `decide`): nothing proves it yet. `deciders`
    /// are the names a `{ decide ... }` tagged it with.
    Open {
        result: Term,
        deciders: Option<Vec<String>>,
    },
}

/// Why a finished proof can't be exported.
#[derive(Debug)]
pub enum ExportError {
    /// Some work variables are left (their ids and typecodes).
    WorkVariables(Vec<(u32, TypeCode)>),
    /// The proof tree can't be built (a citation without the substitution of a variable...).
    Build(String),
}

impl ProofStep {
    pub fn apply(
        apply: Label,
        apply_on: Box<[ProofStep]>,
        result: Term,
        substitutions: Box<Instance>,
    ) -> Self {
        ProofStep::Apply { apply, apply_on, result, substitutions }
    }

    pub fn hyp(label: Label, result: Term) -> Self {
        ProofStep::Hyp { label, result }
    }

    /// A goal left open.
    pub fn open(result: Term, deciders: Option<Vec<String>>) -> Self {
        ProofStep::Open { result, deciders }
    }

    pub fn result(&self) -> &Term {
        match self {
            ProofStep::Apply { result: r, .. } => r,
            ProofStep::Hyp { result: r, .. } => r,
            ProofStep::Open { result: r, .. } => r,
        }
    }

    /// Whether some leaf of the proof is an open goal.
    pub fn has_open_goals(&self) -> bool {
        match self {
            ProofStep::Open { .. } => true,
            ProofStep::Apply { apply_on, .. } => apply_on.iter().any(|s| s.has_open_goals()),
            ProofStep::Hyp { .. } => false,
        }
    }

    /// The open goals of the proof, in order, with their deciders.
    pub fn open_goals(&self) -> Vec<(&Term, &Option<Vec<String>>)> {
        match self {
            ProofStep::Open { result, deciders } => vec![(result, deciders)],
            ProofStep::Apply { apply_on, .. } => apply_on.iter().flat_map(|s| s.open_goals()).collect(),
            ProofStep::Hyp { .. } => vec![],
        }
    }

    /// The same proof with the bindings of `subst` resolved in every result and instance.
    pub fn instantiate(&self, subst: &Subst) -> ProofStep {
        self.map_terms(&|term| instantiate(term, subst))
    }

    /// The same proof with `f` applied to every result and instance term.
    pub fn map_terms(&self, f: &dyn Fn(&Term) -> Term) -> ProofStep {
        match self {
            ProofStep::Apply { apply, apply_on, result, substitutions } => ProofStep::Apply {
                apply: *apply,
                apply_on: apply_on.iter().map(|s| s.map_terms(f)).collect(),
                result: f(result),
                substitutions: Box::new(substitutions.iter().map(|(l, t)| (*l, f(t))).collect()),
            },
            ProofStep::Hyp { label, result } => ProofStep::Hyp { label: *label, result: f(result) },
            ProofStep::Open { result, deciders } => ProofStep::Open { result: f(result), deciders: deciders.clone() },
        }
    }

    /// Visits the terms of the proof in order: for a citation, its instance (by the order of
    /// the variables of the statement), its subproofs, then its result.
    pub fn visit_terms(&self, db: &Db, f: &mut dyn FnMut(&Term)) {
        match self {
            ProofStep::Apply { apply, apply_on, result, substitutions } => {
                for label in db.floating_labels(*apply) {
                    if let Some(term) = substitutions.get(&label) {
                        f(term);
                    }
                }
                for step in apply_on.iter() {
                    step.visit_terms(db, f);
                }
                f(result);
            }
            ProofStep::Hyp { result, .. } | ProofStep::Open { result, .. } => f(result),
        }
    }

    /// The work variables left in the proof, in its results and in the instances of its
    /// citations, in order of first occurrence. A proof which has some is not complete.
    pub fn work_variables(&self, db: &Db) -> Vec<(u32, TypeCode)> {
        let mut found = Vec::new();
        self.visit_terms(db, &mut |term| term.work_variables(&mut found));
        found
    }

    fn add_to_proof_tree_array(
        &self,
        stack_buffer: &mut Vec<u8>,
        arr: &mut ProofTreeArray,
        db: &Db,
    ) -> std::result::Result<Option<usize>, ExportError> {
        let formula_of = |term: &Term| db.formula_of(term).map_err(|e| ExportError::Build(format!("{:?}", e)));
    	match self {
    		ProofStep::Apply { apply, apply_on, result, substitutions, .. } => {
		        let mut hyps = vec![];
		        for step in apply_on.iter() {
		            hyps.extend(step.add_to_proof_tree_array(stack_buffer, arr, db)?);
		        }
                let typecode = db
                    .get_theorem_formulas(*apply)
                    .ok_or_else(|| ExportError::Build(format!("unknown statement {}", db.label_name(*apply))))?
                    .0
                    .get_typecode();
                let mut instance = Substitutions::new();
                for (label, term) in substitutions.iter() {
                    instance.insert(*label, formula_of(term)?);
                }
		        db.build_proof_step(*apply, db.retype(&formula_of(result)?, typecode), hyps, &instance, stack_buffer, arr)
		            .map(Some)
		            .map_err(ExportError::Build)
    		},
    		ProofStep::Hyp { label, result, .. } => {
                let typecode = db.statement_typecode(*label);
                Ok(db.build_proof_hyp(*label, db.retype(&formula_of(result)?, typecode), stack_buffer, arr))
    		},
    		// A proof with open goals is not exported (see `Script::run_proof`).
    		ProofStep::Open { .. } => Ok(None),
    	}
    }

    /// Checks the `$d` constraints of every citation of the proof against the frame of
    /// `theorem`, which the instances of the finished proof allow to settle, and returns
    /// the `$d` the proof needs, as pairs of variable names.
    pub fn distinct_variables(&self, db: &Db, theorem: Option<Label>) -> std::result::Result<BTreeSet<(String, String)>, TacticsError> {
        let mut needed = BTreeSet::new();
        self.collect_distinct_variables(db, theorem, &mut needed)?;
        Ok(needed)
    }

    fn collect_distinct_variables(
        &self,
        db: &Db,
        theorem: Option<Label>,
        needed: &mut BTreeSet<(String, String)>,
    ) -> std::result::Result<(), TacticsError> {
        if let ProofStep::Apply { apply, apply_on, substitutions, .. } = self {
            db.check_distinct_terms(theorem, *apply, substitutions, needed)?;
            for step in apply_on.iter() {
                step.collect_distinct_variables(db, theorem, needed)?;
            }
        }
        Ok(())
    }

    /// Binds each setvar work variable left in the proof (or in `others`) to a distinct setvar
    /// of the database which no term of the proof nor of `others` uses (by name: whichever of
    /// its `$f` a term holds), in database order: a
    /// fresh bound variable, as MMX's `fillSetvars`. Fails if none is left.
    pub fn fill_setvars(&self, db: &Db, others: &[Term], subst: &Subst) -> std::result::Result<Subst, TacticsError> {
        let Some(setvar) = db.get_symbol("setvar".to_string()) else { return Ok(subst.clone()) };
        let mut left = Vec::new();
        let mut used = Vec::new();
        self.visit_terms(db, &mut |term| {
            term.work_variables(&mut left);
            term.variables(&mut used);
        });
        for term in others {
            term.work_variables(&mut left);
            term.variables(&mut used);
        }
        // A variable is used whichever of its `$f` the terms hold: compared by name.
        let used: Vec<String> = used.iter().filter_map(|l| db.floating_variable_name(*l)).collect();
        let mut pool = db
            .floating_of_typecode(setvar)
            .into_iter()
            .filter(|l| db.floating_variable_name(*l).map_or(false, |name| !used.contains(&name)));
        let mut filled = subst.clone();
        for (id, typecode) in left.into_iter().filter(|(_, tc)| *tc == setvar) {
            let label = pool.next().ok_or_else(|| {
                TacticsError::MetavariableUnavailable("no unused setvar is left for a setvar work variable".to_string())
            })?;
            filled = filled.extend(id, Term::Const(label));
            let _ = typecode;
        }
        Ok(filled)
    }

    /// The proof as a proof tree. Fails if work variables are left, or if a citation can't be
    /// written out.
    pub fn as_proof_tree_array(&self, db: &Db) -> std::result::Result<ProofTreeArray, ExportError> {
        let left = self.work_variables(db);
        if !left.is_empty() {
            return Err(ExportError::WorkVariables(left));
        }
        let mut arr = ProofTreeArray::default();
        let mut stack_buffer = vec![];
        arr.qed = self
            .add_to_proof_tree_array(&mut stack_buffer, &mut arr, db)?
            .ok_or_else(|| ExportError::Build("the proof has no conclusion step".to_string()))?;
        Ok(arr)
    }
}

pub struct ProofDefinition {
    theorem: Label,
    tactics: TacticsExpression,
}

impl Display for ProofDefinition {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("proof ")?;
        self.theorem.format(fmt, db)?;
        self.tactics.format(fmt, db)
    }
}

impl Parse for ProofDefinition {
    fn parse(parser: &mut Parser) -> Result<Self> {
        let theorem = parser.parse_theorem_label()?;
        let tactics = parser.parse_tactics()?;
        Ok(ProofDefinition { theorem, tactics })
    }
}

impl ProofDefinition {
    pub fn prove(&self, db: Db, tactics_definitions: TacticsDict, max_depth: usize, trace: Option<TraceSink>) -> std::result::Result<(ProofStep, Context), TacticsError> {
        prove_theorem(self.theorem, &self.tactics, db, tactics_definitions, max_depth, &RunOptions::default(), trace)
    }

    pub fn theorem(&self) -> Label {
        self.theorem
    }

    pub fn tactics(&self) -> &TacticsExpression {
        &self.tactics
    }
}

/// Runs `tactics` on the statement of `theorem`, with its essential hypotheses. Gives the proof
/// with the bindings of its work variables resolved, and the context it was proved in.
pub fn prove_theorem(
    theorem: Label,
    tactics: &TacticsExpression,
    db: Db,
    tactics_definitions: TacticsDict,
    max_depth: usize,
    options: &RunOptions,
    trace: Option<TraceSink>,
) -> std::result::Result<(ProofStep, Context), TacticsError> {
    let say = |text: String| {
        if let Some(trace) = &trace {
            trace(&text);
        }
    };
    if let Some((theorem_formula, essential_hypotheses)) = db.get_theorem_formulas(theorem) {
        say("====================================================\n\n".to_string());
        say(format!("Proof for {:?}:", theorem.to_string(&db)));
        let goal = db.term_of(&theorem_formula, false);
        let hypotheses = essential_hypotheses.iter().map(|(l, f)| (*l, db.term_of(f, false))).collect();
        let mut context =
            Context::new(db.clone(), goal, Some(theorem), hypotheses, tactics_definitions, max_depth, trace.clone());
        context.set_options(options);
        let (step, mut subst) = tactics.execute(&mut context)?;
        if options.fill_setvars {
            subst = step.instantiate(&subst).fill_setvars(&db, &[], &subst)?;
        }
        let context = context.with_subst(subst);
        Ok((step.instantiate(context.subst()), context))
    } else {
        say(format!("Unknown theorem {:?}!", theorem));
        Err(TacticsError::UnknownLabel(theorem))
    }
}
