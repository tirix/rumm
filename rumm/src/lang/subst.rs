//! Immutable substitutions and typed work variables, independent of tactic state.
use super::Term;
use metamath_rs::diag::StmtParseError;
use metamath_rs::formula::TypeCode;
use metamath_rs::grammar::{FormulaNodeBuilder, ParseToken, TokenKind};
use metamath_rs::{Database, Label, Span, StatementType};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Work(u32),
    Model(Label),
}

#[derive(Debug)]
struct Binding {
    key: Key,
    term: Term,
    previous: Option<Arc<Binding>>,
}

/// A persistent stack of bindings. Clones, extensions and fresh allocation share
/// prior cells; lookups search newest first. Model labels occupy a separate namespace.
#[derive(Clone, Debug)]
pub struct Subst {
    bindings: Option<Arc<Binding>>,
    next: u32,
}

impl Default for Subst {
    fn default() -> Self {
        Self {
            bindings: None,
            next: 1,
        }
    }
}

impl Subst {
    /// No binding, the fresh work variables numbered from `next`.
    pub fn starting_at(next: u32) -> Self {
        Self { bindings: None, next }
    }

    /// Adds a binding without modifying this value. Callers constructing bindings
    /// directly must keep them acyclic; `unify` checks this automatically.
    pub fn extend(&self, id: u32, term: Term) -> Self {
        self.bind(Key::Work(id), term)
    }

    fn bind(&self, key: Key, term: Term) -> Self {
        let next = match key {
            Key::Work(id) => self.next.max(id.checked_add(1).expect("work id exhausted")),
            Key::Model(_) => self.next,
        };
        Self {
            bindings: Some(Arc::new(Binding {
                key,
                term,
                previous: self.bindings.clone(),
            })),
            next,
        }
    }

    pub fn lookup(&self, id: u32) -> Option<&Term> {
        self.get(Key::Work(id))
    }

    fn get(&self, key: Key) -> Option<&Term> {
        let mut cell = self.bindings.as_deref();
        while let Some(binding) = cell {
            if binding.key == key {
                return Some(&binding.term);
            }
            cell = binding.previous.as_deref();
        }
        None
    }

    /// The work bindings this value has on top of `base`, which it extends, oldest first.
    pub fn work_bindings_since(&self, base: &Subst) -> Vec<(u32, Term)> {
        let stop = base.bindings.as_ref().map(Arc::as_ptr);
        let mut found = Vec::new();
        let mut cell = self.bindings.as_ref();
        while let Some(binding) = cell {
            if Some(Arc::as_ptr(binding)) == stop {
                break;
            }
            if let Key::Work(id) = binding.key {
                found.push((id, binding.term.clone()));
            }
            cell = binding.previous.as_ref();
        }
        found.reverse();
        found
    }

    pub fn fresh(&self, typecode: TypeCode) -> (Term, Self) {
        let next = self.next.checked_add(1).expect("work id exhausted");
        (
            Term::Work {
                id: self.next,
                typecode,
            },
            Self {
                bindings: self.bindings.clone(),
                next,
            },
        )
    }
}

/// Syntax conversions and label types collected once from a loaded database.
#[derive(Debug)]
pub struct Conversions {
    conversions: HashMap<(TypeCode, TypeCode), Label>,
    types: HashMap<Label, TypeCode>,
}

impl Conversions {
    pub fn new(database: &Database) -> Self {
        let names = database.name_result();
        let grammar = database.grammar_result();
        let mut result = Self {
            conversions: HashMap::new(),
            types: HashMap::new(),
        };
        for stmt in database.statements() {
            if !matches!(
                stmt.statement_type(),
                StatementType::Floating | StatementType::Axiom | StatementType::Provable
            ) {
                continue;
            }
            let label = names
                .lookup_label(stmt.label())
                .expect("loaded statement label")
                .atom;
            let to = database.label_typecode(label);
            result.types.insert(label, to);
            if stmt.statement_type() == StatementType::Axiom
                && stmt.math_len() == 2
                && to != grammar.provable_typecode()
            {
                if let Some(float) = names.lookup_float(stmt.math_at(1).slice) {
                    if float.typecode_atom != to {
                        result.conversions.insert((float.typecode_atom, to), label);
                    }
                }
            }
        }
        result
    }

    pub fn lookup(&self, from: TypeCode, to: TypeCode) -> Option<Label> {
        self.conversions.get(&(from, to)).copied()
    }

    /// The typecode of a term: the one of its root.
    pub fn typecode(&self, term: &Term) -> TypeCode {
        match term {
            Term::Work { typecode, .. } => *typecode,
            Term::Const(l) | Term::Model(l) | Term::Node(l, _) => self.types[l],
        }
    }
}

fn key(term: &Term) -> Option<Key> {
    match term {
        Term::Work { id, .. } => Some(Key::Work(*id)),
        Term::Model(label) => Some(Key::Model(*label)),
        _ => None,
    }
}

/// Resolves work and model bindings through chains and inside syntax nodes.
pub fn instantiate(term: &Term, subst: &Subst) -> Term {
    if let Some(bound) = key(term).and_then(|k| subst.get(k)) {
        return instantiate(bound, subst);
    }
    match term {
        Term::Node(label, children) => Term::Node(
            *label,
            children.iter().map(|t| instantiate(t, subst)).collect(),
        ),
        other => other.clone(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UnifyError {
    #[error("work variable type {work:?} cannot hold term type {term:?}")]
    Typecode { work: TypeCode, term: TypeCode },
    #[error("variable occurs in its binding")]
    Occurs,
    #[error("term heads or arities differ")]
    Clash,
}

fn occurs(needle: Key, term: &Term) -> bool {
    key(term) == Some(needle)
        || match term {
            Term::Node(_, children) => children.iter().any(|t| occurs(needle, t)),
            _ => false,
        }
}

/// Extends `subst` transactionally. Work bindings check types and insert a syntax
/// conversion when available. Model variables retain the legacy untyped behavior.
pub fn unify(
    a: &Term,
    b: &Term,
    subst: &Subst,
    conversions: &Conversions,
) -> Result<Subst, UnifyError> {
    let (a, b) = (instantiate(a, subst), instantiate(b, subst));
    if a == b {
        return Ok(subst.clone());
    }
    // Bind models first: this keeps a work variable's own type when both are leaves.
    let (variable, mut term) = match (&a, &b) {
        (Term::Model(_), _) => (&a, b.clone()),
        (_, Term::Model(_)) => (&b, a.clone()),
        // Two work variables of different types: bind the one that can hold the
        // other through a conversion, so the result does not depend on argument order.
        (Term::Work { typecode: ta, .. }, Term::Work { typecode: tb, .. })
            if ta != tb && conversions.lookup(*tb, *ta).is_none() =>
        {
            (&b, a.clone())
        }
        (Term::Work { .. }, _) => (&a, b.clone()),
        (_, Term::Work { .. }) => (&b, a.clone()),
        (Term::Node(x, xs), Term::Node(y, ys)) if x == y && xs.len() == ys.len() => {
            return xs
                .iter()
                .zip(ys)
                .try_fold(subst.clone(), |s, (x, y)| unify(x, y, &s, conversions));
        }
        _ => return Err(UnifyError::Clash),
    };
    let binding = key(variable).expect("bindable leaf");
    if occurs(binding, &term) {
        return Err(UnifyError::Occurs);
    }
    if let Term::Work { typecode: work, .. } = variable {
        let tc = conversions.typecode(&term);
        if *work != tc {
            let label = conversions.lookup(tc, *work).ok_or(UnifyError::Typecode {
                work: *work,
                term: tc,
            })?;
            term = Term::Node(label, vec![term]);
        }
    }
    Ok(subst.bind(binding, term))
}

/// The knife parser builds these terms directly, without declaring work symbols.
pub struct TermBuilder {
    pub model: bool,
}

impl FormulaNodeBuilder for TermBuilder {
    type Node = Term;
    type WorkVar = u32;
    fn variable(&mut self, label: Label) -> Term {
        if self.model {
            Term::Model(label)
        } else {
            Term::Const(label)
        }
    }
    fn work_var(&mut self, id: u32, typecode: TypeCode) -> Term {
        Term::Work { id, typecode }
    }
    fn node(&mut self, label: Label, children: Vec<Term>) -> Term {
        Term::Node(label, children)
    }
}

#[derive(Clone, Copy)]
pub struct TermToken {
    pub kind: TokenKind<u32>,
    pub span: Span,
}

impl ParseToken for TermToken {
    type WorkVar = u32;
    fn span(&self) -> Span {
        self.span
    }
    fn kind(&self) -> TokenKind<u32> {
        self.kind
    }
}

/// Parses a formula body (without its typecode) into a term. A token `work` knows is a work
/// variable (its id and typecode); the others are symbols of the database. With `model`, the
/// variables are bindable (`Term::Model`).
pub fn parse_term(
    database: &Database,
    body: &str,
    work: &dyn Fn(&str) -> Option<(u32, TypeCode)>,
    model: bool,
) -> Result<Term, StmtParseError> {
    let nset = database.name_result();
    let mut offset = 0;
    let mut tokens = Vec::new();
    for text in body.split_whitespace() {
        let start = offset + body[offset..].find(text).expect("token in body");
        offset = start + text.len();
        let span = Span::new(start as _, offset as _);
        let kind = match work(text) {
            Some((id, tc)) => TokenKind::WorkVar(id, tc),
            None => TokenKind::Symbol(
                nset.lookup_symbol(text.as_bytes()).ok_or(StmtParseError::ParsedStatementNoTypeCode)?.atom,
            ),
        };
        tokens.push(TermToken { kind, span });
    }
    let grammar = database.grammar_result();
    grammar
        .parse_formula_with(
            &mut tokens.iter().copied().map(Ok),
            &grammar.typecodes(),
            false,
            nset,
            &mut TermBuilder { model },
        )
        .map(|(term, _)| term)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn database() -> Database {
        let mut db = Database::new(metamath_rs::database::DbOptions {
            incremental: true,
            ..Default::default()
        });
        db.parse(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/workvar.mm").to_owned(),
            vec![],
        );
        db.grammar_pass();
        db.stmt_parse_pass();
        assert!(db.diag_notations().is_empty(), "{:?}", db.diag_notations());
        db
    }

    fn tc(db: &Database, name: &str) -> TypeCode {
        db.name_result()
            .lookup_symbol(name.as_bytes())
            .unwrap()
            .atom
    }

    fn label(db: &Database, name: &str) -> Label {
        db.name_result().lookup_label(name.as_bytes()).unwrap().atom
    }

    fn work(db: &Database, id: u32, name: &str) -> Term {
        Term::Work {
            id,
            typecode: tc(db, name),
        }
    }

    /// A work variable function giving each new name the next id above the table's highest,
    /// over `letters` (as the parser did when it kept a name table).
    fn named<'a>(
        names: &'a std::cell::RefCell<HashMap<String, u32>>,
        letters: &'a dyn Fn(char) -> Option<TypeCode>,
    ) -> impl Fn(&str) -> Option<(u32, TypeCode)> + 'a {
        move |text: &str| {
            let mut chars = text.chars();
            if chars.next() != Some('&') {
                return None;
            }
            let typecode = letters(chars.next()?)?;
            let digits = chars.as_str();
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut names = names.borrow_mut();
            let id = match names.get(text) {
                Some(id) => *id,
                None => {
                    let id = names.values().copied().max().unwrap_or(0) + 1;
                    names.insert(text.to_owned(), id);
                    id
                }
            };
            Some((id, typecode))
        }
    }

    fn parse(db: &Database, text: &str, names: &mut HashMap<String, u32>) -> Term {
        let cell = std::cell::RefCell::new(std::mem::take(names));
        let letters = |c: char| match c {
            'W' => Some(tc(db, "wff")),
            'C' => Some(tc(db, "class")),
            'S' => Some(tc(db, "setvar")),
            _ => None,
        };
        let result = parse_term(db, text, &named(&cell, &letters), false);
        *names = cell.into_inner();
        result
        .unwrap_or_else(|error| panic!("parsing {:?}: {:?}", text, error))
    }

    #[test]
    fn work_class_to_wff_is_a_typed_error() {
        let db = database();
        assert!(
            matches!(unify(&work(&db, 1, "class"), &parse(&db, "ph", &mut HashMap::new()),
            &Subst::default(), &Conversions::new(&db)),
            Err(UnifyError::Typecode { work, term }) if work == tc(&db, "class") && term == tc(&db, "wff"))
        );
    }

    #[test]
    fn work_class_to_setvar_binds_through_cv() {
        let db = database();
        let conv = Conversions::new(&db);
        assert_eq!(
            conv.lookup(tc(&db, "setvar"), tc(&db, "class")),
            Some(label(&db, "cv"))
        );
        assert_eq!(conv.lookup(tc(&db, "class"), tc(&db, "setvar")), None);
        let w = work(&db, 1, "class");
        let x = Term::Const(label(&db, "vx"));
        let s = unify(&w, &x, &Subst::default(), &conv).unwrap();
        assert_eq!(instantiate(&w, &s), Term::Node(label(&db, "cv"), vec![x]));
    }

    #[test]
    fn subst_is_immutable() {
        let db = database();
        let s1 = Subst::default();
        let t = Term::Const(label(&db, "wph"));
        let s2 = s1.extend(1, t.clone());
        let (w, s3) = s1.fresh(tc(&db, "wff"));
        assert_eq!(s1.lookup(1), None);
        assert_eq!(s1.fresh(tc(&db, "wff")).0, w);
        assert_eq!(s2.lookup(1), Some(&t));
        assert_ne!(s3.fresh(tc(&db, "wff")).0, w);
        assert_ne!(s2.fresh(tc(&db, "wff")).0, w);
    }

    #[test]
    fn twenty_fresh_without_the_database() {
        let db = database();
        let wff = tc(&db, "wff");
        drop(db);
        let mut s = Subst::default();
        let mut ids = HashSet::new();
        for _ in 0..20 {
            let (w, next) = s.fresh(wff);
            match w {
                Term::Work { id, typecode } => {
                    assert_eq!(typecode, wff);
                    assert!(ids.insert(id));
                }
                _ => panic!("expected work variable"),
            }
            s = next;
        }
        assert_eq!(ids.len(), 20);
        assert!(ids.contains(&1));
    }

    #[test]
    fn work_setvar_and_work_class_unify_in_either_order() {
        let db = database();
        let conv = Conversions::new(&db);
        let (s, c) = (work(&db, 1, "setvar"), work(&db, 2, "class"));
        let expected = Term::Node(label(&db, "cv"), vec![s.clone()]);
        for (x, y) in [(&s, &c), (&c, &s)] {
            let out = unify(x, y, &Subst::default(), &conv).expect("binds through cv");
            assert_eq!(instantiate(&c, &out), expected);
            assert_eq!(instantiate(&s, &out), s);
        }
    }

    #[test]
    fn occurs_check() {
        let db = database();
        let w = work(&db, 1, "wff");
        let t = Term::Node(
            label(&db, "wi"),
            vec![w.clone(), Term::Const(label(&db, "wph"))],
        );
        assert!(matches!(
            unify(&w, &t, &Subst::default(), &Conversions::new(&db)),
            Err(UnifyError::Occurs)
        ));
    }

    #[test]
    fn parse_two_work_variables_undeclared() {
        let db = database();
        let mut names = HashMap::from([("&W99".to_owned(), 99)]);
        let term = parse(&db, "( &W1 -> &W2 )", &mut names);
        assert_eq!(
            term,
            Term::Node(
                label(&db, "wi"),
                vec![work(&db, 100, "wff"), work(&db, 101, "wff")]
            )
        );
        assert_eq!(
            parse(&db, "( &W1 -> &W1 )", &mut names),
            Term::Node(
                label(&db, "wi"),
                vec![work(&db, 100, "wff"), work(&db, 100, "wff")]
            )
        );
        assert_eq!(
            parse(&db, "&C1 = A", &mut names),
            Term::Node(
                label(&db, "wceq"),
                vec![work(&db, 102, "class"), Term::Const(label(&db, "cA"))]
            )
        );
        // No outer-parentheses fallback: only the database grammar is accepted (0601bal A).
        let letters = |c: char| (c == 'C').then(|| tc(&db, "class"));
        let cell = std::cell::RefCell::new(names.clone());
        assert!(parse_term(&db, "( &C1 = A )", &named(&cell, &letters), false).is_err());
        assert!(parse_term(&db, "( ( ph -> ps ) )", &named(&cell, &letters), false).is_err());
        assert!(db.name_result().lookup_symbol(b"&W1").is_none());
        // A final conversion reduction delivered by knife remains a syntax node.
        let token = TermToken {
            kind: TokenKind::WorkVar(103, tc(&db, "setvar")),
            span: Span::new(0, 3),
        };
        let (converted, _) = db
            .grammar_result()
            .parse_formula_with(
                &mut std::iter::once(Ok(token)),
                &[tc(&db, "class")],
                false,
                db.name_result(),
                &mut TermBuilder { model: false },
            )
            .unwrap();
        assert_eq!(
            converted,
            Term::Node(label(&db, "cv"), vec![work(&db, 103, "setvar")])
        );
    }

    #[test]
    fn unify_then_instantiate_resolves_chains() {
        let db = database();
        let conv = Conversions::new(&db);
        let mut names = HashMap::new();
        let a = parse(&db, "&W1", &mut names);
        let b = parse(&db, "( &W2 -> ph )", &mut names);
        let s = unify(&a, &b, &Subst::default(), &conv).unwrap();
        let w2 = parse(&db, "&W2", &mut names);
        let ps = parse(&db, "ps", &mut names);
        let s2 = unify(&w2, &ps, &s, &conv).unwrap();
        assert_eq!(instantiate(&a, &s2), parse(&db, "( ps -> ph )", &mut names));
        assert_eq!(instantiate(&a, &s), b);
        assert!(matches!(unify(&w2, &a, &s, &conv), Err(UnifyError::Occurs)));
    }

    #[test]
    fn models_bind_in_separate_namespace_and_failures_leave_input_unchanged() {
        let db = database();
        let conv = Conversions::new(&db);
        let model = Term::Model(label(&db, "wph"));
        let w = work(&db, 1, "wff");
        let s = unify(&model, &w, &Subst::default(), &conv).unwrap();
        let ps = Term::Const(label(&db, "wps"));
        let s2 = unify(&ps, &w, &s, &conv).unwrap();
        assert_eq!(instantiate(&model, &s2), ps);
        assert_eq!(instantiate(&model, &s), w);
        let a = Term::Node(
            label(&db, "wi"),
            vec![w.clone(), Term::Const(label(&db, "wph"))],
        );
        let b = Term::Node(label(&db, "wi"), vec![ps.clone(), ps]);
        assert!(matches!(unify(&a, &b, &s, &conv), Err(UnifyError::Clash)));
        assert!(s.lookup(1).is_none());
        assert_eq!(
            parse_term(&db, "ph", &|_| None, true).unwrap(),
            model
        );
    }

    #[test]
    fn formula_of_rejects_work_at_any_depth() {
        let raw = database();
        let mut db = super::super::Db::default();
        db.set_verbose(false);
        db.parse(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/workvar.mm"
        ))
        .unwrap();
        let w = work(&raw, 1, "wff");
        assert!(db.formula_of(&w).is_err());
        // Use labels from Db itself, whose synthetic declarations may change atoms.
        let database = db.database();
        let wi = label(&database, "wi");
        let ph = label(&database, "wph");
        drop(database);
        let t = Term::Node(wi, vec![w.clone(), Term::Const(ph)]);
        assert!(db.formula_of(&t).is_err());
        assert_eq!(
            w.replace_model(&mut |_| panic!("work is not a model"))
                .unwrap(),
            w
        );
    }
}
