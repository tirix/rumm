//! Formulas as plain terms, for the proof state of the tactics (see `lang::subst`).
//!
//! `Formula::unify` binds the variables of one side only (the model); the variables of the
//! other side are constants. A proof state has open goals holding *work variables*
//! (metavariables, `&W1`) which an applied tactic must be able to bind, while the variables
//! of the theorem being proved stay constants, and the variables of the cited statement are
//! bound as usual. So the goal's formula and the statement's are turned into terms here,
//! unified with both kinds of variable bindable, and the result is turned back into formulas
//! (through the symbols and the grammar, as `Formula` exposes no constructor).

use super::Db;
use crate::tactics::{TacticsError, TacticsResult};
use metamath_rs::formula::TypeCode;
use metamath_rs::grammar::FormulaToken;
use metamath_rs::statement::SymbolType;
use metamath_rs::{as_str, Database, Formula, Label, Span};
use std::collections::HashMap;

/// A formula as a tree. `Const` stands for itself, `Work` is a work variable (independent of
/// the database: a declared metavariable is converted to one at the edge, see `Context`) and
/// `Model` is a cited statement variable.
#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    Const(Label),
    /// A work variable independent of database declarations.
    Work { id: u32, typecode: metamath_rs::formula::TypeCode },
    Model(Label),
    Node(Label, Vec<Term>),
}

impl Term {
    fn contains_work(&self) -> bool {
        match self {
            Term::Work { .. } => true,
            Term::Node(_, children) => children.iter().any(Term::contains_work),
            _ => false,
        }
    }

    /// Replaces the `Model` variables left in the term, by `f(variable)`.
    pub fn replace_model(&self, f: &mut dyn FnMut(Label) -> TacticsResult<Term>) -> TacticsResult<Term> {
        Ok(match self {
            Term::Model(label) => f(*label)?,
            Term::Node(label, children) => {
                Term::Node(*label, children.iter().map(|c| c.replace_model(f)).collect::<TacticsResult<Vec<_>>>()?)
            }
            other => other.clone(),
        })
    }

    /// Replaces the work variables of the term, by `f(id, typecode)`, left to right.
    pub fn replace_work(
        &self,
        f: &mut dyn FnMut(u32, metamath_rs::formula::TypeCode) -> TacticsResult<Term>,
    ) -> TacticsResult<Term> {
        Ok(match self {
            Term::Work { id, typecode } => f(*id, *typecode)?,
            Term::Node(label, children) => {
                Term::Node(*label, children.iter().map(|c| c.replace_work(f)).collect::<TacticsResult<Vec<_>>>()?)
            }
            other => other.clone(),
        })
    }

    /// Whether some work variable is left in the term.
    pub fn has_work(&self) -> bool {
        self.contains_work()
    }

    /// The work variables of the term, in order of first occurrence.
    pub fn work_variables(&self, into: &mut Vec<(u32, TypeCode)>) {
        match self {
            Term::Work { id, typecode } => {
                if !into.iter().any(|(known, _)| known == id) {
                    into.push((*id, *typecode));
                }
            }
            Term::Node(_, children) => children.iter().for_each(|c| c.work_variables(into)),
            _ => {}
        }
    }

    /// The variables of the term (the labels of its `$f`), in order of first occurrence.
    pub fn variables(&self, into: &mut Vec<Label>) {
        match self {
            Term::Const(l) | Term::Model(l) => {
                if !into.contains(l) {
                    into.push(*l);
                }
            }
            Term::Node(_, children) => children.iter().for_each(|c| c.variables(into)),
            Term::Work { .. } => {}
        }
    }

    /// The variable this term is, if it is one: a variable of the database or a work variable.
    fn as_var(&self) -> Option<Var> {
        match self {
            Term::Const(l) | Term::Model(l) => Some(Var::Label(*l)),
            Term::Work { id, .. } => Some(Var::Work(*id)),
            Term::Node(..) => None,
        }
    }

    /// Whether two terms are the same formula: a variable is the same whether it is bindable
    /// (`Model`) or not (`Const`).
    pub fn same(&self, other: &Term) -> bool {
        match (self, other) {
            (Term::Const(a) | Term::Model(a), Term::Const(b) | Term::Model(b)) => a == b,
            (Term::Work { id: a, .. }, Term::Work { id: b, .. }) => a == b,
            (Term::Node(a, xs), Term::Node(b, ys)) => {
                a == b && xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| x.same(y))
            }
            _ => false,
        }
    }

    /// The same term with its variables as constants (`Model` becomes `Const`).
    pub fn rigid(&self) -> Term {
        match self {
            Term::Model(l) => Term::Const(*l),
            Term::Node(label, children) => Term::Node(*label, children.iter().map(Term::rigid).collect()),
            other => other.clone(),
        }
    }

    /// The term with the variables `map` holds replaced by their values (once: the values are
    /// not substituted again), as `Formula::substitute` does.
    pub fn substitute(&self, map: &VarMap) -> Term {
        if map.is_empty() {
            return self.clone();
        }
        if let Some(value) = self.as_var().and_then(|v| map.get(&v)) {
            return value.clone();
        }
        match self {
            Term::Node(label, children) => Term::Node(*label, children.iter().map(|c| c.substitute(map)).collect()),
            other => other.clone(),
        }
    }

    /// The term with each subterm which is `old` replaced by `new`, as `Formula::replace` does.
    pub fn replace(&self, old: &Term, new: &Term) -> Term {
        if self.same(old) {
            return new.clone();
        }
        match self {
            Term::Node(label, children) => Term::Node(*label, children.iter().map(|c| c.replace(old, new)).collect()),
            other => other.clone(),
        }
    }

    /// Matches this term with the `model`, as `Formula::unify` does: the variables of the model
    /// (of the database, or work variables) are bound in `map` to the subterms of this term
    /// they face, or must face the same subterm as their binding; the variables of this term
    /// stand for themselves. Fails (with `map` partly extended) if the model doesn't match.
    pub fn match_model(&self, model: &Term, map: &mut VarMap) -> bool {
        if let Some(var) = model.as_var() {
            return match map.get(&var) {
                Some(bound) => self.same(bound),
                None => {
                    map.insert(var, self.clone());
                    true
                }
            };
        }
        match (self, model) {
            (Term::Node(a, xs), Term::Node(b, ys)) if a == b && xs.len() == ys.len() => {
                xs.iter().zip(ys).all(|(x, y)| x.match_model(y, map))
            }
            _ => false,
        }
    }
}

/// A variable a match binds: a variable of the database (by its `$f` label) or a work variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Var {
    Label(Label),
    Work(u32),
}

/// What a match bound: the terms of the variables of the model, as `Substitutions` for formulas.
pub type VarMap = HashMap<Var, Term>;

/// The statement instance of a citation: the term of each `$f` of the cited statement.
pub type Instance = HashMap<Label, Term>;

/// The bindings of a match which are variables of the database, as the instance of a citation.
pub fn instance_of(map: &VarMap) -> Instance {
    map.iter().filter_map(|(var, term)| if let Var::Label(l) = var { Some((*l, term.clone())) } else { None }).collect()
}

/// An instance, as bindings of the variables of the database.
pub fn map_of(instance: &Instance) -> VarMap {
    instance.iter().map(|(l, t)| (Var::Label(*l), t.clone())).collect()
}

/// The work variables named in scripts and states (`&W7`) have a fixed id, from their letter and
/// index, below `FRESH_BASE`; those a run creates have ids from `FRESH_BASE` up, and are named
/// only when the result is written out.
pub const FRESH_BASE: u32 = 1 << 25;
const INDEX_BITS: u32 = 20;

/// The id of the work variable `&<letter><index>`.
pub fn named_work_id(letter: char, index: usize) -> Option<u32> {
    if !letter.is_ascii_uppercase() || index == 0 || index >= (1 << INDEX_BITS) {
        return None;
    }
    Some(((letter as u32 - 'A' as u32 + 1) << INDEX_BITS) | index as u32)
}

/// The letter and index of a named work variable (`None` for a fresh one).
pub fn work_name(id: u32) -> Option<(char, usize)> {
    if id >= FRESH_BASE {
        return None;
    }
    let letter = (id >> INDEX_BITS) as u8;
    let index = (id & ((1 << INDEX_BITS) - 1)) as usize;
    if letter == 0 || letter > 26 || index == 0 {
        return None;
    }
    Some(((b'A' + letter - 1) as char, index))
}

/// The letter and index of a work variable's name, `&W7` → `('W', 7)`.
pub fn parse_work_name(name: &str) -> Option<(char, usize)> {
    let rest = name.strip_prefix('&')?;
    let mut chars = rest.chars();
    let letter = chars.next().filter(char::is_ascii_uppercase)?;
    let digits = chars.as_str();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((letter, digits.parse().ok()?))
}

impl Db {
    /// How many subterms a node of this syntax axiom has: its variables.
    fn arity(database: &Database, label: Label) -> usize {
        let Some(sref) = database.statement_by_label(label) else { return 0 };
        let nset = database.name_result();
        sref.math_iter()
            .skip(1)
            .filter(|token| nset.lookup_symbol(token.slice).map(|s| s.stype == SymbolType::Variable).unwrap_or(false))
            .count()
    }

    /// The term of a formula of the database. With `model`, its variables are those of a
    /// cited statement (bindable, `Term::Model`); else they are constants.
    pub fn term_of(&self, formula: &Formula, model: bool) -> Term {
        let database = self.database();
        let mut labels = formula.labels_iter().peekable();
        fn build(database: &Database, labels: &mut dyn Iterator<Item = (Label, bool)>, model: bool) -> Term {
            let (label, is_variable) = labels.next().expect("a formula is a complete tree");
            if is_variable {
                if model {
                    Term::Model(label)
                } else {
                    Term::Const(label)
                }
            } else {
                let arity = Db::arity(database, label);
                Term::Node(label, (0..arity).map(|_| build(database, labels, model)).collect())
            }
        }
        build(&database, &mut labels, model)
    }

    /// The symbols of a term (without its typecode), its work variables written by `name`.
    pub fn term_text(&self, term: &Term, name: &mut dyn FnMut(u32, TypeCode) -> String) -> String {
        let database = self.database();
        let mut out = Vec::new();
        Self::write_tokens(&database, term, &mut out, name);
        out.join(" ")
    }

    fn write_tokens(database: &Database, term: &Term, out: &mut Vec<String>, name: &mut dyn FnMut(u32, TypeCode) -> String) {
        match term {
            Term::Work { id, typecode } => out.push(name(*id, *typecode)),
            Term::Const(l) | Term::Model(l) => {
                if let Some(sref) = database.statement_by_label(*l) {
                    out.push(as_str(sref.math_at(1).slice).to_string());
                }
            }
            Term::Node(label, children) => {
                let Some(sref) = database.statement_by_label(*label) else { return };
                let nset = database.name_result();
                let mut children = children.iter();
                for token in sref.math_iter().skip(1) {
                    let is_variable =
                        nset.lookup_symbol(token.slice).map(|s| s.stype == SymbolType::Variable).unwrap_or(false);
                    if !is_variable {
                        out.push(as_str(token.slice).to_string());
                    } else if let Some(child) = children.next() {
                        Self::write_tokens(database, child, out, name);
                    }
                }
            }
        }
    }

    /// The tokens of a term, as a formula would write them.
    fn flatten(database: &Database, term: &Term, out: &mut Vec<String>) -> TacticsResult<()> {
        match term {
            Term::Work { .. } => return Err(TacticsError::UnificationFailed),
            Term::Const(l) | Term::Model(l) => {
                if let Some(sref) = database.statement_by_label(*l) {
                    out.push(as_str(sref.math_at(1).slice).to_string());
                }
            }
            Term::Node(label, children) => {
                let Some(sref) = database.statement_by_label(*label) else { return Err(TacticsError::UnificationFailed) };
                let nset = database.name_result();
                let mut children = children.iter();
                for token in sref.math_iter().skip(1) {
                    let is_variable =
                        nset.lookup_symbol(token.slice).map(|s| s.stype == SymbolType::Variable).unwrap_or(false);
                    if !is_variable {
                        out.push(as_str(token.slice).to_string());
                    } else if let Some(child) = children.next() {
                        Self::flatten(database, child, out)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn root_label(term: &Term) -> Option<Label> {
        match term {
            Term::Const(l) | Term::Model(l) | Term::Node(l, _) => Some(*l),
            Term::Work { .. } => None,
        }
    }

    /// The formula of a term, whose typecode is the one of its root.
    pub fn formula_of(&self, term: &Term) -> TacticsResult<Formula> {
        if term.contains_work() {
            return Err(TacticsError::UnificationFailed);
        }
        let database = self.database();
        let root = Self::root_label(term).ok_or(TacticsError::UnificationFailed)?;
        let typecode = database.label_typecode(root);
        if let Term::Const(l) | Term::Model(l) = term {
            return Ok(Formula::from_float(*l, typecode));
        }
        let mut tokens = Vec::new();
        Self::flatten(&database, term, &mut tokens)?;
        let nset = database.name_result();
        let symbols: Vec<std::result::Result<FormulaToken, _>> = tokens
            .iter()
            .map(|name| {
                nset.lookup_symbol(name.as_bytes())
                    .map(|s| Ok(FormulaToken { symbol: s.atom, span: Span::new(0, 0) }))
                    .unwrap_or(Err(metamath_rs::diag::StmtParseError::ParsedStatementNoTypeCode))
            })
            .collect();
        database
            .grammar_result()
            .parse_formula(&mut symbols.into_iter(), &[typecode], false, nset)
            .map_err(|_| TacticsError::UnificationFailed)
    }
}
