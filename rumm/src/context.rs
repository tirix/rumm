use std::sync::Arc;
use crate::tactics::Tactics;
use crate::tactics::TacticsError;
use crate::tactics::TacticsResult;
use crate::lang::ProofStep;
use crate::lang::{instantiate, named_work_id, work_name, Conversions, Db, Letters, Subst, Term, VarMap, FRESH_BASE};
use crate::lang::TacticsDefinition;
use crate::lang::TacticsDict;
use core::fmt::{Debug, Formatter};
use metamath_rs::Formula;
use metamath_rs::formula::TypeCode;
use metamath_rs::Label;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// Where the trace of a proof search goes: called with each line, indented by depth.
/// The batch command line prints them on stdout; a library user decides.
pub type TraceSink = Arc<dyn Fn(&str)>;

/// The default limit on the nesting depth of tactics, see `Context::max_depth`.
pub const DEFAULT_MAX_DEPTH: usize = 100;

/// The hypotheses a proof may cite, by label, as terms.
pub type TermHypotheses = Vec<(Label, Term)>;

/// How the work variables of a result are named when it is written out (the edge of a run).
/// A work variable read from a script or a state keeps its name (`&W7`); one the run created is
/// given the next index of its letter after `highest` (the highest index in use), in the order
/// it is asked for. This is the only naming: the tactics themselves never name a work variable.
#[derive(Clone, Debug, Default)]
pub struct Naming {
    highest: BTreeMap<char, usize>,
    assigned: HashMap<u32, (char, usize)>,
    letters: Letters,
}

impl Naming {
    /// A naming whose fresh names come after `highest`, by letter, the letter of a typecode
    /// given by `letters`.
    pub fn new(highest: BTreeMap<char, usize>, letters: Letters) -> Self {
        Naming { highest, assigned: HashMap::new(), letters }
    }

    /// The letter and index of the work variable `id`, of typecode `typecode`.
    pub fn name(&mut self, db: &Db, id: u32, typecode: TypeCode) -> TacticsResult<(char, usize)> {
        if let Some(name) = work_name(id) {
            return Ok(name);
        }
        if let Some(name) = self.assigned.get(&id) {
            return Ok(*name);
        }
        let letter = self.letters.letter(typecode).ok_or_else(|| {
            TacticsError::MetavariableUnavailable(format!("no work variable letter for typecode {}", db.typecode_atom_name(typecode)))
        })?;
        let next = self.highest.entry(letter).or_insert(0);
        *next += 1;
        let name = (letter, *next);
        self.assigned.insert(id, name);
        Ok(name)
    }

    /// The text of the work variable `id` (`&W7`).
    pub fn text(&mut self, db: &Db, id: u32, typecode: TypeCode) -> TacticsResult<String> {
        let (letter, index) = self.name(db, id, typecode)?;
        Ok(format!("&{}{}", letter, index))
    }

    /// Names the fresh work variables of `term`, left to right.
    pub fn visit(&mut self, db: &Db, term: &Term) -> TacticsResult<()> {
        let mut found = Vec::new();
        term.work_variables(&mut found);
        for (id, typecode) in found {
            self.name(db, id, typecode)?;
        }
        Ok(())
    }

    /// The id the work variable `id` has once named (itself, for a named one).
    pub fn named_id(&mut self, db: &Db, id: u32, typecode: TypeCode) -> TacticsResult<u32> {
        let (letter, index) = self.name(db, id, typecode)?;
        named_work_id(letter, index).ok_or_else(|| TacticsError::MetavariableUnavailable(format!("&{}{}", letter, index)))
    }

    /// The highest index of each letter named so far.
    pub fn highest(&self) -> &BTreeMap<char, usize> {
        &self.highest
    }
}

#[derive(Clone)]
pub struct Context {
    pub(crate) db: Db,
    /// The goal, a term holding work variables.
    goal: Term,
    /// The bindings of the work variables, threaded through the tactics: a tactic returns
    /// the one it extended along with its proof step.
    subst: Subst,
    conversions: Rc<Conversions>,
    /// The theorem being proved, which gives the database position and the `$d` of the goal.
    /// `None` for a goal which is not a database theorem.
    theorem: Option<Label>,
    hypotheses: Rc<TermHypotheses>,
    subgoals: Vec<(Term, ProofStep)>,
    tactics_definitions: TacticsDict,
    /// What the matches in scope bound: substituted in the formulas of the script.
    variables: VarMap,
    label_variables: HashMap<String, Label>,
    tactics_variables: HashMap<String, Arc<dyn Tactics>>,
    formula_variables: HashMap<String, Term>,
    subst_variables: HashMap<String, VarMap>,
    depth: usize,
    max_depth: usize,
    trace: Option<TraceSink>,
    /// Whether the tactics run for a proof state (`apply` request): `?` leaves an open goal.
    /// See `Context::stepwise`.
    stepwise: bool,
    /// Whether statements after the goal's theorem may be cited (`--cite-later`): the goal is
    /// then treated as if it were appended at the end of the database.
    cite_later: bool,
    /// Whether the `$d` a proof needs and the theorem doesn't declare are adopted (`--adopt-dv`)
    /// rather than refused.
    adopt_dv: bool,
}

/// The options of a run which change what a proof may be (see `rumm.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunOptions {
    /// `--cite-later`: cite statements after the theorem.
    pub cite_later: bool,
    /// `--fill-setvars`: each setvar work variable left unbound becomes an unused setvar.
    pub fill_setvars: bool,
    /// `--adopt-dv`: the `$d` the proof needs are adopted for the theorem, not refused.
    pub adopt_dv: bool,
}

impl Debug for Context {
    fn fmt(&self, _formatter: &mut Formatter) -> std::result::Result<(), std::fmt::Error> {
        Ok(())
    }
}

impl<'a> Context {
    pub fn new(
        db: Db,
        goal: Term,
        theorem: Option<Label>,
        hypotheses: TermHypotheses,
        tactics_definitions: TacticsDict,
        max_depth: usize,
        trace: Option<TraceSink>,
    ) -> Self {
        let conversions = Rc::new(Conversions::new(&db.database()));
        Context {
            goal,
            subst: Subst::starting_at(FRESH_BASE),
            conversions,
            db,
            theorem,
            hypotheses: Rc::new(hypotheses),
            subgoals: vec![],
            tactics_definitions,
            variables: VarMap::default(),
            label_variables: HashMap::default(),
            tactics_variables: HashMap::default(),
            formula_variables: HashMap::default(),
            subst_variables: HashMap::default(),
            depth: 0,
            max_depth,
            trace,
            stepwise: false,
            cite_later: false,
            adopt_dv: false,
        }
    }

    /// Fails with `DepthLimitExceeded` once tactics are nested deeper than the limit.
    /// A tactics which keeps calling itself (directly or through others) ends up here,
    /// as a failure which `try` can recover from, rather than overflowing the stack.
    pub fn check_depth(&self) -> TacticsResult<()> {
        if self.depth > self.max_depth {
            Err(TacticsError::DepthLimitExceeded(self.max_depth))
        } else {
            Ok(())
        }
    }

    /// Whether the trace goes somewhere: its lines are only built then.
    pub fn tracing(&self) -> bool {
        self.trace.is_some()
    }

    /// Adds `message` to the trace, at the depth of this context. `message` is only formatted when
    /// the trace goes somewhere (pass `format_args!(...)`, not `&format!(...)`).
    pub fn message(&self, message: impl std::fmt::Display) {
        if let Some(trace) = &self.trace {
            trace(&format!("{:indent$}{message}", "", indent = self.depth));
        }
    }

    pub fn enter(&self, message: impl std::fmt::Display) {
        if self.tracing() {
            self.message(format_args!("Proving {}", self.show(&self.instantiate(&self.goal))));
            self.message(format_args!(">> {message}"));
        }
    }

    pub fn exit(&self, message: impl std::fmt::Display) {
        self.message(format_args!("<< {message}"));
    }

    /// The text of a term with its typecode, for the trace: a work variable the run created is
    /// `&?<n>`.
    pub fn show(&self, term: &Term) -> String {
        let body = self.db.term_text(term, &mut |id, _| match work_name(id) {
            Some((letter, index)) => format!("&{}{}", letter, index),
            None => format!("&?{}", id - FRESH_BASE + 1),
        });
        format!("{} {}", self.db.typecode_atom_name(self.conversions.typecode(term)), body)
    }

    pub fn get_tactics_definition(&self, name: String) -> Option<&TacticsDefinition> {
        self.tactics_definitions.get(name)
    }

    /// A context one level deeper, with the same state.
    fn deeper(&self) -> Self {
        let mut context = self.clone();
        context.depth += 1;
        context
    }

    /// A context for proving `goal`, with the same bindings.
    pub fn with_goal(&self, goal: Term) -> Self {
        let mut context = self.deeper();
        context.goal = goal;
        context
    }

    /// A context for proving `goal`, under the bindings `subst`.
    pub fn with_goal_in(&self, goal: Term, subst: Subst) -> Self {
        let mut context = self.with_goal(goal);
        context.subst = subst;
        context
    }

    /// The same context under the bindings `subst`.
    pub fn with_subst(&self, subst: Subst) -> Self {
        let mut context = self.clone();
        context.subst = subst;
        context
    }

    /// A context one level deeper, with the bindings of `v` in scope too.
    pub fn with_variables(&self, v: &VarMap) -> Self {
        let mut context = self.deeper();
        for (var, term) in v {
            context.variables.insert(*var, term.clone());
        }
        context
    }

    /// The same context (same depth), with the bindings of `v` in scope too.
    pub fn with_scope(&self, v: &VarMap) -> Self {
        let mut context = self.clone();
        for (var, term) in v {
            context.variables.insert(*var, term.clone());
        }
        context
    }

    pub fn without_variables(&self) -> Self {
        let mut context = self.deeper();
        context.variables = VarMap::default();
        context
    }

    pub fn add_subgoal(&mut self, goal: Term, step: ProofStep) {
        self.subgoals.push((goal, step));
    }
    pub fn add_label_variable(&mut self, id: String, label: Label) {
        self.label_variables.insert(id, label);
    }
    pub fn add_tactics_variable(&mut self, id: String, tactics: Arc<dyn Tactics>) {
        self.tactics_variables.insert(id, tactics);
    }
    pub fn add_formula_variable(&mut self, id: String, formula: Term) {
        self.formula_variables.insert(id, formula);
    }
    pub fn add_substitution_variable(&mut self, id: String, subst: VarMap) {
        self.subst_variables.insert(id, subst);
    }

    pub fn get_label_variable(&self, id: String) -> Option<Label> {
        self.label_variables.get(&id).map(|l| *l)
    }
    pub fn get_tactics_variable(&self, id: String) -> Option<Arc<dyn Tactics>> {
        self.tactics_variables.get(&id).map(|t| t.clone())
    }
    pub fn get_formula_variable(&self, id: String) -> Option<Term> {
        self.formula_variables.get(&id).map(|f| f.clone())
    }
    pub fn get_substitution_variable(&self, id: String) -> Option<&VarMap> {
        self.subst_variables.get(&id)
    }

    /// Makes this the context of a stepwise run: `?` leaves an open goal.
    pub fn set_stepwise(&mut self) {
        self.stepwise = true;
    }

    pub fn stepwise(&self) -> bool {
        self.stepwise
    }

    /// The bindings of the work variables in force for this context.
    pub fn subst(&self) -> &Subst {
        &self.subst
    }

    pub fn conversions(&self) -> &Conversions {
        &self.conversions
    }

    /// The term of a formula, with the variables of the theorem as constants.
    pub fn term_of(&self, formula: &Formula) -> Term {
        self.db.term_of(formula, false)
    }

    /// The term of a cited statement's formula: its variables are `Term::Model`s.
    pub fn model_term_of(&self, formula: &Formula) -> Term {
        self.db.term_of(formula, true)
    }

    /// The statement and the essential hypotheses of `label`, as terms whose variables are
    /// `Term::Model`s (bindable).
    pub fn statement_terms(&self, label: Label) -> Option<(Term, Vec<(Label, Term)>)> {
        let (conclusion, hyps) = self.db.get_theorem_formulas(label)?;
        Some((self.model_term_of(&conclusion), hyps.iter().map(|(l, f)| (*l, self.model_term_of(f))).collect()))
    }

    /// `term` with the bindings of this context resolved.
    pub fn instantiate(&self, term: &Term) -> Term {
        instantiate(term, &self.subst)
    }

    /// The goal, with the bindings of this context resolved.
    pub fn goal_term(&self) -> Term {
        self.instantiate(&self.goal)
    }

    pub fn theorem(&self) -> Option<Label> {
        self.theorem
    }

    pub fn goal(&self) -> &Term {
        &self.goal
    }
    pub fn subgoals(&self) -> &Vec<(Term, ProofStep)> {
        &self.subgoals
    }
    pub fn variables(&self) -> &VarMap {
        &self.variables
    }
    pub fn hypotheses(&self) -> &TermHypotheses {
        &self.hypotheses
    }
    /// Lets this context (and those made from it) cite statements after the goal's theorem.
    pub fn set_cite_later(&mut self, cite_later: bool) {
        self.cite_later = cite_later;
    }

    /// Applies the options of a run.
    pub fn set_options(&mut self, options: &RunOptions) {
        self.cite_later = options.cite_later;
        self.adopt_dv = options.adopt_dv;
    }

    /// The theorem whose frame the `$d` of the citations are checked against: `None` with
    /// `adopt_dv` (any pair of distinct variables is then accepted, and becomes a `$d` of the
    /// result; a pair sharing a variable still fails).
    pub fn dv_theorem(&self) -> Option<Label> {
        if self.adopt_dv { None } else { self.theorem }
    }

    /// The theorem whose position bounds what may be cited: `None` (no bound) with `cite_later`.
    pub fn order_bound(&self) -> Option<Label> {
        if self.cite_later { None } else { self.theorem }
    }

    /// The statements which may be cited in the proof being built (those before the theorem).
    pub fn statements(&self, filter: impl Fn(bool, &[u8]) -> bool) -> impl Iterator<Item = (Label, Formula, crate::lang::Hypotheses)> + '_ {
        self.db.statements(self.order_bound(), filter)
    }
}
