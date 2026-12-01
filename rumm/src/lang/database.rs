use crate::error::{Error, Result};
use crate::lang::Display;
use crate::lang::{named_work_id, parse_term, parse_work_name, Conversions, Instance, Letters, Term};

/// The work variable a name stands for (`&W7`): its fixed id, and the typecode of its letter.
pub fn work_of_name(letters: &Letters, name: &str) -> Option<(u32, TypeCode)> {
    let (letter, index) = parse_work_name(name)?;
    Some((named_work_id(letter, index)?, letters.typecode(letter)?))
}
use crate::tactics::{TacticsResult, TacticsError};

use colored::*;
use core::cell::RefCell;
use core::fmt::Formatter;
use metamath_rs::as_str;
use metamath_rs::database::DbOptions;
use metamath_rs::formula::{Substitutions, TypeCode};
use metamath_rs::proof::ProofTreeArray;
use metamath_rs::verify::ProofBuilder;
use metamath_rs::Database;
use metamath_rs::Formula;
use metamath_rs::Label;
use metamath_rs::StatementType;
use metamath_rs::Symbol;
use metamath_rs::scopeck::{FrameRef, Hyp};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Bound;
use std::ops::Deref;
use std::io::Write;
use std::sync::Arc;

/// A type for representing theorem essential hypotheses: a label and the corresponding formula.
pub type Hypotheses = Box<[(Label, Formula)]>;

/// The highest index of each work variable letter (`&W3`, `&C12`...) used in a text: the work
/// variables a run creates are named after them.
pub fn scan_metavariables(text: &str) -> BTreeMap<char, usize> {
    let mut used = BTreeMap::new();
    for token in text.split_whitespace() {
        if let Some((letter, index)) = parse_work_name(token) {
            let highest = used.entry(letter).or_insert(0);
            *highest = (*highest).max(index);
        }
    }
    used
}

/// A symbol which only work variables may use: two or more characters starting with `&`
/// (decision 4 of epic 0601; the bare `&`, a constant of set.mm, is allowed).
pub fn is_reserved_symbol(symbol: &str) -> bool {
    symbol.len() >= 2 && symbol.starts_with('&')
}

#[derive(Clone)]
pub struct Db {
    intern: Arc<RefCell<Database>>,
    /// The letter table of the work variables (see `Letters`), derived when the database is
    /// loaded unless a caller gives its own (`with_letters`).
    letters: Arc<RefCell<Letters>>,
    /// How many times the database was parsed.
    parses: Arc<RefCell<usize>>,
    /// Whether loading prints its progress on stdout (the batch command line does).
    verbose: bool,
}

impl Default for Db {
    fn default() -> Self {
        let options = DbOptions {
            incremental: true,
            autosplit: false,
            ..Default::default()
        };
        Db {
            intern: Arc::new(RefCell::new(Database::new(options))),
            letters: Arc::new(RefCell::new(Letters::default())),
            parses: Arc::new(RefCell::new(0)),
            verbose: true,
        }
    }
}

impl Db {
    /// Chooses whether loading prints its progress on stdout (the default), or nothing.
    pub fn set_verbose(&mut self, verbose: bool) {
        self.verbose = verbose;
    }

    fn progress(&self, text: String) {
        if self.verbose {
            print!("{}", text);
        }
    }

    /// Loads the database `filename`, as it is: work variables are not declared in it.
    /// A database which declares a symbol reserved for work variables (`&W1`, see
    /// `is_reserved_symbol`) is refused, with an error naming the first one.
    pub fn parse(&mut self, filename: &str) -> Result {
        self.progress(format!("Loading \"{}\" ... ", filename));
        {
            let mut database = self.intern.borrow_mut();
            database.parse(filename.to_string(), vec![]);
            *self.parses.borrow_mut() += 1;
            if let Some(symbol) = Self::first_reserved_symbol(&database) {
                return Err(Error::MetavariableError(format!(
                    "the database declares the symbol \"{}\": symbols of two or more characters starting with `&` are reserved for work variables",
                    symbol
                )));
            }
        }
        self.check_diagnostics(filename)?;
        self.progress(format!("{}\n", "ok".green()));
        self.run_passes(filename)?;
        *self.letters.borrow_mut() = Letters::derive(&self.intern.borrow());
        Ok(())
    }

    /// The first symbol of a `$v` or `$c` of the database which is reserved for work variables.
    fn first_reserved_symbol(database: &Database) -> Option<String> {
        for sref in database.statements() {
            if matches!(sref.statement_type(), StatementType::Variable | StatementType::Constant) {
                for token in sref.math_iter() {
                    let symbol = as_str(token.slice);
                    if is_reserved_symbol(symbol) {
                        return Some(symbol.to_string());
                    }
                }
            }
        }
        None
    }

    fn check_diagnostics(&self, filename: &str) -> Result {
        let err = self.intern.borrow().diag_notations();
        if !err.is_empty() {
            return Err(Error::DBError(filename.to_string(), err));
        }
        Ok(())
    }

    fn run_passes(&self, filename: &str) -> Result {
        let mut database = self.intern.borrow_mut();
        self.progress(format!("Building \"{}\" grammar... ", filename));
        database.grammar_pass();
        let gerr = database.diag_notations();
        if !gerr.is_empty() {
            return Err(Error::DBError(filename.to_string(), gerr).into());
        }
        self.progress(format!("{}\n", "ok".green()));

        self.progress(format!("Parsing \"{}\"... ", filename));
        database.stmt_parse_pass();
        let gerr = database.diag_notations();
        if !gerr.is_empty() {
            return Err(Error::DBError(filename.to_string(), gerr).into());
        }
        self.progress(format!("{}\n", "ok".green()));
        Ok(())
    }

    /// How many times the database was parsed (once, when loaded).
    pub fn parses(&self) -> usize {
        *self.parses.borrow()
    }

    /// The letter table of the work variables.
    pub fn letters(&self) -> Letters {
        self.letters.borrow().clone()
    }

    /// The same database, with its own letter table `letters` (the database itself is shared).
    pub fn with_letters(&self, letters: Letters) -> Db {
        let mut db = self.clone();
        db.letters = Arc::new(RefCell::new(letters));
        db
    }

    /// The letter of the work variables of a typecode.
    pub fn work_letter(&self, typecode: TypeCode) -> Option<char> {
        self.letters.borrow().letter(typecode)
    }

    /// How many symbols and labels the database has (to check that nothing is added to it).
    pub fn sizes(&self) -> (usize, usize) {
        let database = self.intern.borrow();
        let mut symbols = 0;
        let mut labels = 0;
        for sref in database.statements() {
            if matches!(sref.statement_type(), StatementType::Variable | StatementType::Constant) {
                symbols += sref.math_len() as usize;
            }
            if !sref.label().is_empty() {
                labels += 1;
            }
        }
        (symbols, labels)
    }

    /// The term of a formula text without its typecode (`( ph -> &W1 )`): its work variables
    /// by the letter table (each name has its fixed id, see `named_work_id`). With `model`,
    /// its variables are bindable (`Term::Model`).
    pub fn parse_body(&self, body: &str, model: bool) -> std::result::Result<Term, String> {
        let letters = self.letters();
        let database = self.intern.borrow();
        let nset = database.name_result();
        for name in body.split_whitespace() {
            if parse_work_name(name).is_none() && nset.lookup_symbol(name.as_bytes()).is_none() {
                return Err(format!("unknown symbol {}", name));
            }
            if let Some((letter, _)) = parse_work_name(name) {
                if letters.typecode(letter).is_none() {
                    return Err(format!("no typecode for the work variable letter {} ({})", letter, name));
                }
            }
        }
        parse_term(&database, body, &|name| work_of_name(&letters, name), model)
            .map_err(|e| format!("cannot parse the expression: {:?}", e))
    }

    pub(crate) fn database(&self) -> std::cell::Ref<'_, Database> {
        self.intern.borrow()
    }

    /// Points each step of `arr` which cites the `$f` of a variable of `theorem`'s frame at the
    /// `$f` which types it in that frame. A database may type a variable by a local `$f` in one
    /// block and by a global one later (set.mm's `vx.tru` and `vx`, around `trujust`), and the
    /// grammar writes formulas with the global one, which the proof of `theorem` can't cite.
    pub fn use_frame_floats(&self, theorem: Label, arr: &mut ProofTreeArray) {
        let database = self.intern.borrow();
        let Some(frame) = database.get_frame(theorem) else { return };
        let nset = database.name_result();
        let mut own: HashMap<String, metamath_rs::statement::StatementAddress> = HashMap::new();
        for label in frame.floating() {
            if let (Some(name), Some(lookup)) = (Self::variable_name(&database, label), nset.lookup_label(nset.atom_name(label))) {
                own.insert(name, lookup.address);
            }
        }
        for tree in arr.trees.iter_mut() {
            let sref = database.statement_by_address(tree.address);
            if sref.statement_type() != StatementType::Floating || !tree.children.is_empty() {
                continue;
            }
            if let Some(address) = own.get(as_str(sref.math_at(1).slice)) {
                tree.address = *address;
            }
        }
    }

    /// The variables of a typecode, one `$f` label each, in database order: a variable which
    /// has several `$f` (set.mm's `vx.wal`, `vx.cv`, ..., then the global `vx`) is given by its
    /// last one, the global one when there is one, which is the one the grammar writes.
    pub fn floating_of_typecode(&self, typecode: TypeCode) -> Vec<Label> {
        let database = self.intern.borrow();
        let nset = database.name_result();
        let mut by_name: Vec<(String, Label)> = Vec::new();
        for s in database.statements().filter(|s| s.statement_type() == StatementType::Floating) {
            if nset.lookup_symbol(s.math_at(0).slice).map(|sym| sym.atom) != Some(typecode) {
                continue;
            }
            let Some(label) = nset.lookup_label(s.label()).map(|l| l.atom) else { continue };
            let name = as_str(s.math_at(1).slice).to_string();
            by_name.retain(|(known, _)| *known != name);
            by_name.push((name, label));
        }
        by_name.into_iter().map(|(_, label)| label).collect()
    }

    /// The name of the variable of the `$f` hypothesis `label` (`x` for `vx` and `vx.wal`).
    pub fn floating_variable_name(&self, label: Label) -> Option<String> {
        Self::variable_name(&self.intern.borrow(), label)
    }

    /// The `$f` labels of a statement's frame, which key its substitutions, in order.
    pub fn floating_labels(&self, label: Label) -> Vec<Label> {
        let database = self.intern.borrow();
        database.get_frame(label).map(|frame| frame.floating().collect()).unwrap_or_default()
    }

    /// Whether `label` names an axiom or a provable statement, which a step may cite.
    pub fn is_assertion(&self, label: Label) -> bool {
        let database = self.intern.borrow();
        database
            .statement_by_label(label)
            .map(|sref| matches!(sref.statement_type(), StatementType::Axiom | StatementType::Provable))
            .unwrap_or(false)
    }

    /// `count` distinct labels of the database, which stand for the hypotheses of a theorem
    /// with no database statement (a new theorem): a hypothesis step only needs a label to
    /// be told from the others.
    pub fn placeholder_labels(&self, count: usize) -> Vec<Label> {
        let database = self.intern.borrow();
        let nset = database.name_result();
        database
            .statements()
            .filter_map(|sref| nset.lookup_label(sref.label()).map(|l| l.atom))
            .take(count)
            .collect()
    }

    /// The name of the typecode of a formula.
    pub fn typecode_name(&self, formula: &Formula) -> String {
        let database = self.intern.borrow();
        as_str(database.name_result().atom_name(formula.get_typecode())).to_string()
    }

    /// The typecode of a statement (`|-` for a provable one).
    pub fn statement_typecode(&self, label: Label) -> TypeCode {
        self.intern.borrow().label_typecode(label)
    }

    /// The same formula, with `typecode` as its typecode (`Formula` keeps its own, which a
    /// formula built from a term takes from its root).
    pub fn retype(&self, formula: &Formula, typecode: TypeCode) -> Formula {
        match formula.get_by_path(&[]) {
            Some(root) => {
                let mut whole = Substitutions::new();
                whole.insert(root, formula.clone());
                Formula::from_float(root, typecode).substitute(&whole)
            }
            None => formula.clone(),
        }
    }

    pub fn get_symbol(&self, name: String) -> Option<Symbol> {
        let database = self.intern.borrow();
        Some(database
            .name_result()
            .lookup_symbol(name.as_bytes())?
            .atom
        )
    }

    pub fn get_theorem_label(&self, name: String) -> Option<Label> {
        let database = self.intern.borrow();
        Some(database
            .name_result()
            .lookup_label(name.as_bytes())?.atom
        )
    }

    pub fn get_theorem_formulas(&self, label: Label) -> Option<(Formula, Hypotheses)> {
        let database = self.intern.borrow();
        let sref = database.statement_by_label(label)?;
        let formula = database.stmt_parse_result().get_formula(&sref)?.clone();
        let frame = database.get_frame(label)?;
        let hypotheses: Vec<(Label, Formula)> = frame.essentials().map(|(l,f)| { (l, f.clone()) }).collect();
        Some((formula, hypotheses.into_boxed_slice()))
    }

    /// `term` as a term of the typecode of the `$f` `label`: as it is, or wrapped in the syntax
    /// conversion between the two typecodes (`cv` from `setvar` to `class`).
    pub fn ensure_term_type(&self, term: Term, label: Label, conversions: &Conversions) -> TacticsResult<Term> {
        let target_tc = self.statement_typecode(label);
        let source_tc = conversions.typecode(&term);
        if target_tc == source_tc {
            return Ok(term);
        }
        match conversions.lookup(source_tc, target_tc) {
            Some(conversion) => Ok(Term::Node(conversion, vec![term])),
            None => Err(TacticsError::WrongTypecode(source_tc, target_tc, label)),
        }
    }

    /// The name of a typecode (`wff`).
    pub fn typecode_atom_name(&self, typecode: TypeCode) -> String {
        let database = self.intern.borrow();
        as_str(database.name_result().atom_name(typecode)).to_string()
    }

    /// Whether the statement `cited` may be cited in the proof of `theorem`: it must come
    /// before it in the database. A goal with no database position (`theorem` is `None`,
    /// as for a new theorem) may cite every statement, as if it were appended at the end.
    pub fn precedes(&self, cited: Label, theorem: Option<Label>) -> bool {
        match theorem {
            None => true,
            Some(theorem) => {
                let database = self.intern.borrow();
                // An unknown label can't be placed; it is rejected where it is looked up.
                matches!(database.cmp_label(&cited, &theorem), Some(std::cmp::Ordering::Less) | None)
            }
        }
    }

    pub fn label_name(&self, label: Label) -> String {
        let database = self.intern.borrow();
        as_str(database.name_result().atom_name(label)).to_string()
    }

    /// The statements which may be cited in the proof of `theorem` (all of them if `None`,
    /// see `precedes`), in database order.
    pub fn statements(&self, theorem: Option<Label>, filter: impl Fn(bool, &[u8]) -> bool) -> impl Iterator<Item = (Label, Formula, Hypotheses)> + '_ {
        let database = self.intern.borrow();
        let nset = database.name_result().clone();
        let provable = database.grammar_result().provable_typecode();
        let end = match theorem.and_then(|t| nset.lookup_label(nset.atom_name(t))) {
            Some(lookup) => Bound::Excluded(lookup.address),
            None => Bound::Unbounded,
        };
        database.statements_range_address((Bound::Unbounded, end)).filter_map(move |sref| {
            match sref.statement_type() {
                StatementType::Axiom | StatementType::Provable => {
                    let is_axiom = sref.statement_type() == StatementType::Axiom;
                    let name = sref.label();
                    if nset.get_atom(&sref.math_at(0)) == provable && filter(is_axiom, name) {
                        let label = nset.lookup_label(name)?.atom;
                        let (formula, hyps) = self.get_theorem_formulas(label)?;
                        Some((label, formula, hyps))
                    } else { None }
                },
                _ => None,
            }
        }).collect::<Vec<_>>().into_iter()
    }

    /// Add a hypothesis step to a proof array
    pub fn build_proof_hyp(
        &self,
        label: Label,
        formula: Formula,
        stack_buffer: &mut Vec<u8>,
        arr: &mut ProofTreeArray,
    ) -> Option<usize> {
        let database = self.intern.borrow();
        let nset = database.name_result().clone();
        let token = nset.atom_name(label);
        let address = nset.lookup_label(token)?.address;
        let range = formula.as_ref(&database).append_to_stack_buffer(stack_buffer);
        Some(arr.build(address, Default::default(), stack_buffer, range))
    }

    /// Add a normal step to a proof array
    pub fn build_proof_step(
        &self,
        label: Label,
        formula: Formula,
        mand_hyps: Vec<usize>,
        substitutions: &Substitutions,
        stack_buffer: &mut Vec<u8>,
        arr: &mut ProofTreeArray,
    ) -> std::result::Result<usize, String> {
        let database = self.intern.borrow();
        let token = database.name_result().atom_name(label);
        let unknown = || format!("unknown statement {}", as_str(token));
        let address = database.name_result().lookup_label(token).ok_or_else(unknown)?.address;
        let range = formula.as_ref(&database).append_to_stack_buffer(stack_buffer);
        let frame = database.get_frame(label).ok_or_else(unknown)?;
        let mut hyps = vec![];
        for label in frame.floating() {
            let formula = &substitutions.get(label).ok_or_else(|| {
                format!("While building proof using {}: No substitution for {}", as_str(token), as_str(database.name_result().atom_name(label)))
            })?;
            let proof_tree_index = formula.as_ref(&database).build_syntax_proof::<usize, Vec<usize>>(
                stack_buffer,
                arr,
            );
            hyps.push(proof_tree_index);
        }
        hyps.extend(mand_hyps);
        Ok(arr.build(address, hyps, stack_buffer, range))
    }

    /// The name of the variable of a `$f` hypothesis label.
    fn variable_name(database: &Database, label: Label) -> Option<String> {
        let sref = database.statement_by_label(label)?;
        Some(as_str(sref.math_at(1).slice).to_string())
    }

    /// The variables of a frame, by `$f` label, with their index in the frame.
    fn frame_variables(frame: &FrameRef<'_>) -> Vec<(Label, usize)> {
        let indices = frame.hypotheses.iter().filter_map(|hyp| match hyp {
            Hyp::Floating(_, index, _) => Some(*index),
            _ => None,
        });
        frame.floating().zip(indices).collect()
    }

    /// Checks the `$d` constraints of the statement `cited` for a citation instantiating it
    /// with `instance` (its terms with the bindings known so far resolved), as `check_distinct`
    /// does for formulas.
    ///
    /// For each mandatory `$d x y` of `cited`, the terms substituted for `x` and `y` may not
    /// share a variable (nor a work variable), and every pair made of one variable of each must
    /// be declared disjoint in the frame of `theorem` (any pair when `theorem` is `None`, a new
    /// theorem). A pair involving a work variable can't be decided yet, and is skipped: the
    /// check is run again on the finished proof. So are `$d` whose variables are not bound.
    ///
    /// The goal variable pairs which the citation relies on are added to `needed`, by name.
    pub fn check_distinct_terms(
        &self,
        theorem: Option<Label>,
        cited: Label,
        instance: &Instance,
        needed: &mut BTreeSet<(String, String)>,
    ) -> TacticsResult<()> {
        let database = self.intern.borrow();
        let cited_frame = match database.get_frame(cited) {
            Some(frame) if !frame.mandatory_dv.is_empty() => frame,
            _ => return Ok(()),
        };
        let cited_vars: HashMap<usize, Label> = Self::frame_variables(&cited_frame)
            .into_iter()
            .map(|(label, index)| (index, label))
            .collect();
        let goal_frame = theorem.and_then(|t| database.get_frame(t));
        let goal_vars: HashMap<String, usize> = goal_frame
            .as_ref()
            .map(|f| {
                f.var_list.iter().enumerate()
                    .map(|(index, atom)| (as_str(database.name_result().atom_name(*atom)).to_string(), index))
                    .collect()
            })
            .unwrap_or_default();
        let name = |label: Label| Self::variable_name(&database, label).unwrap_or_default();
        let cited_name = as_str(database.name_result().atom_name(cited)).to_string();
        for &(i, j) in cited_frame.mandatory_dv.iter() {
            let (Some(li), Some(lj)) = (cited_vars.get(&i), cited_vars.get(&j)) else { continue };
            let (Some(ti), Some(tj)) = (instance.get(li), instance.get(lj)) else { continue };
            let (mut works_i, mut works_j) = (vec![], vec![]);
            ti.work_variables(&mut works_i);
            tj.work_variables(&mut works_j);
            if let Some((shared, _)) = works_i.iter().find(|(a, _)| works_j.iter().any(|(b, _)| a == b)) {
                return Err(TacticsError::DistinctVariable(format!(
                    "{} requires {} and {} to be disjoint, but both contain the same work variable ({})",
                    cited_name, name(*li), name(*lj), shared
                )));
            }
            let (mut vars_i, mut vars_j) = (vec![], vec![]);
            ti.variables(&mut vars_i);
            tj.variables(&mut vars_j);
            for &a in &vars_i {
                for &b in &vars_j {
                    let (na, nb) = (name(a), name(b));
                    // By name: a variable may be held by two of its `$f` (`vx.wal` and `vx`).
                    if a == b || na == nb {
                        return Err(TacticsError::DistinctVariable(format!(
                            "{} requires {} and {} to be disjoint, but both contain {}",
                            cited_name, name(*li), name(*lj), na
                        )));
                    }
                    if na.starts_with('&') || nb.starts_with('&') {
                        continue;
                    }
                    if let Some(goal_frame) = &goal_frame {
                        let declared = match (goal_vars.get(&na), goal_vars.get(&nb)) {
                            (Some(&ia), Some(&ib)) => goal_frame.optional_dv[ia].has_bit(ib),
                            _ => false,
                        };
                        if !declared {
                            return Err(TacticsError::DistinctVariable(format!(
                                "{} requires {} and {} to be disjoint, but the theorem doesn't declare $d {} {}",
                                cited_name, name(*li), name(*lj), na, nb
                            )));
                        }
                    }
                    needed.insert(if na <= nb { (na, nb) } else { (nb, na) });
                }
            }
        }
        Ok(())
    }

    /// Exports a proof as an mmp worksheet, starting with the `$d` lines it needs.
    pub fn export_mmp<W: Write>(&self, theorem: Label, distinct: &BTreeSet<(String, String)>, arr: &ProofTreeArray, out: &mut W) {
        for (a, b) in distinct {
            writeln!(out, "$d {} {}", a, b).unwrap();
        }
        let database = self.intern.borrow();
        let thm_label = database.name_result().atom_name(theorem);
        database.export_mmp_proof_tree(thm_label, arr, out).unwrap();
    }
}

impl Display for Symbol {
    fn format(&self, f: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        let database = db.intern.borrow();
        f.write_str(as_str(
            database.name_result().atom_name(*self),
        ))
    }
}

// Label and Symbol are actually both synonyms for `Atom`, no need to duplicate definition.
//
// impl Display for Label {
// 	fn format(&self, f: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
// 		f.write_str(&db.label_str(self))
// 	}
// }

impl Display for Formula {
    fn format(&self, f: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        let database = db.intern.borrow();
        std::fmt::Display::fmt(&self.as_ref(&database), f)
    }
}

impl Display for Substitutions {
    fn format(&self, f: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        let database = db.intern.borrow();
        std::fmt::Debug::fmt(&self.as_ref(&database), f)
    }
}

// impl Display for Substitutions {
//     fn format(&self, f: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
//         for (l,fmla) in self.0.iter() {
//             f.write_str("\n    ")?;
//             l.format(f, db)?;
//             f.write_str(" => ")?;
//             fmla.format(f, db)?;
//         }
//         Ok(())
//     }
// }

impl Display for Box<Substitutions> {
    fn format(&self, f: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        self.deref().format(f, db)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn dv_db() -> Db {
        let mut db = Db::default();
        db.parse(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/dv.mm")).unwrap();
        db
    }

    fn label(db: &Db, name: &str) -> Label {
        db.get_theorem_label(name.to_string()).unwrap()
    }

    fn cited(db: &Db, theorem: Option<Label>) -> Vec<String> {
        db.statements(theorem, |_, _| true).map(|(l, _, _)| db.label_name(l)).collect()
    }

    /// A goal with no database position (a new theorem) may cite every statement.
    #[test]
    fn goal_without_position_cites_every_statement() {
        let db = dv_db();
        let everything = cited(&db, None);
        assert!(everything.contains(&"later".to_string()));
        assert_eq!(everything.last().unwrap(), "later");
        assert!(db.precedes(label(&db, "later"), None));
        // A goal at a position cites only what is before it.
        let before_earlier = cited(&db, Some(label(&db, "earlier")));
        assert!(before_earlier.contains(&"ax-5".to_string()));
        assert!(!before_earlier.contains(&"earlier".to_string()));
        assert!(!before_earlier.contains(&"later".to_string()));
        assert!(db.precedes(label(&db, "ax-5"), Some(label(&db, "earlier"))));
        assert!(!db.precedes(label(&db, "earlier"), Some(label(&db, "earlier"))));
        assert!(!db.precedes(label(&db, "later"), Some(label(&db, "earlier"))));
    }

    /// Without a database theorem there is no frame declaring `$d`: distinct variables are
    /// accepted, and are the `$d` which the new theorem needs. Shared variables never are.
    #[test]
    fn goal_without_position_needs_the_distinct_variables() {
        let db = dv_db();
        let var = |name: &str| Term::Const(label(&db, name));
        let ax5 = label(&db, "ax-5");

        let instance = Instance::from([(label(&db, "wph"), var("wps")), (label(&db, "vx"), var("vx"))]);
        let mut needed = BTreeSet::new();
        db.check_distinct_terms(None, ax5, &instance, &mut needed).unwrap();
        assert_eq!(needed.into_iter().collect::<Vec<_>>(), vec![("ps".to_string(), "x".to_string())]);

        // Unbound variables, and work variables, are deferred.
        let wff = db.statement_typecode(label(&db, "wph"));
        let deferred = Instance::from([(label(&db, "wph"), Term::Work { id: 1, typecode: wff }), (label(&db, "vx"), var("vx"))]);
        let mut needed = BTreeSet::new();
        db.check_distinct_terms(None, ax5, &deferred, &mut needed).unwrap();
        db.check_distinct_terms(None, ax5, &Instance::new(), &mut needed).unwrap();
        assert!(needed.is_empty());

        // The same variable on both sides: a violation whatever the goal.
        let shared = Instance::from([(label(&db, "wph"), var("vx")), (label(&db, "vx"), var("vx"))]);
        assert!(db.check_distinct_terms(None, ax5, &shared, &mut BTreeSet::new()).is_err());
    }

    fn fixture(name: &str) -> String {
        format!("{}/tests/fixtures/{}", env!("CARGO_MANIFEST_DIR"), name)
    }

    fn letters(db: &Db) -> Vec<(char, String)> {
        db.letters().entries().map(|(l, t)| (l, db.typecode_atom_name(t))).collect()
    }

    /// The letters follow MMX's work variable tags: first letter of the typecode not yet taken.
    #[test]
    fn letters_are_derived_from_the_typecodes() {
        let mut db = Db::default();
        db.parse(&fixture("meta.mm")).unwrap();
        assert_eq!(letters(&db), vec![('C', "class".to_string()), ('W', "wff".to_string())]);
        // dv.mm: `wff` then `setvar`.
        assert_eq!(letters(&dv_db()), vec![('S', "setvar".to_string()), ('W', "wff".to_string())]);
        let mut peano = Db::default();
        peano.parse(&fixture("peano.mm")).unwrap();
        assert_eq!(
            letters(&peano),
            vec![('T', "term".to_string()), ('V', "var".to_string()), ('W', "wff".to_string())]
        );
    }

    /// The highest index of each letter a text uses, which fresh work variables are named after.
    /// Nothing is declared in the database for them.
    #[test]
    fn scripts_give_the_highest_index_of_each_letter() {
        let used = scan_metavariables("$ ( &W9 -> &C12 = &C12x ) $ &x1 &W &W2 // &S7");
        assert_eq!(used, BTreeMap::from([('S', 7), ('W', 9), ('C', 12)]));
        let mut db = Db::default();
        db.parse(&fixture("meta.mm")).unwrap();
        assert!(db.get_symbol("&W1".to_string()).is_none());
        assert_eq!(db.parses(), 1);
    }

    /// A work variable needs no declaration: `&W40` parses on a database which declares none.
    #[test]
    fn work_variables_parse_without_a_declaration() {
        let mut db = Db::default();
        db.parse(&fixture("meta.mm")).unwrap();
        let sizes = db.sizes();
        let term = db.parse_body("( &W40 -> &W1 )", false).unwrap();
        let mut works = vec![];
        term.work_variables(&mut works);
        assert_eq!(works.len(), 2);
        assert_eq!(db.sizes(), sizes);
        assert!(db.parse_body("( &X1 -> &W1 )", false).is_err(), "no typecode for X");
    }

    /// The labels `rumm.mv.*` are labels like any other.
    #[test]
    fn a_database_using_the_former_metavariable_prefix_loads() {
        let mut db = Db::default();
        db.parse(&fixture("reserved.mm")).unwrap();
        assert!(db.get_theorem_label("rumm.mv.W1".to_string()).is_some());
    }

    /// A database declaring a symbol reserved for work variables is refused, naming it.
    #[test]
    fn a_database_declaring_a_reserved_symbol_is_refused() {
        for (file, symbol) in [("declares_amp_W1.mm", "&W1"), ("declares_amp_x.mm", "&x"), ("declares_amp_foo.mm", "&foo"), ("upstream_examples.mm", "&W1")] {
            let mut db = Db::default();
            db.set_verbose(false);
            let error = format!("{}", db.parse(&fixture(file)).unwrap_err());
            assert!(error.contains(&format!("\"{}\"", symbol)), "{}: {}", file, error);
            assert!(!error.contains("Redeclared"), "{}: {}", file, error);
        }
        assert!(!is_reserved_symbol("&"));
        assert!(is_reserved_symbol("&x"));
    }
}
