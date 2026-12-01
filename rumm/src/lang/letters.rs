//! The letter table of the work variables: `&W1` is a wff because `W` is the letter of `wff`.
//!
//! Work variables are written `&` + an uppercase letter + an index, and the letter gives the
//! typecode. The table is used only where work variables are read and written (scripts, states,
//! output). A caller may supply its own (an `apply` request's `work_var_types`, for mm-ide
//! `MMX.workVarTypes()`); else it is derived from the database the way MMX derives its work
//! variable tags.

use metamath_rs::formula::TypeCode;
use metamath_rs::{as_str, Database, StatementType};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Letters {
    typecodes: BTreeMap<char, TypeCode>,
}

impl Letters {
    /// The table MMX derives: the typecodes with a `$f`, in order of their first `$f`, each
    /// taking the first letter of its uppercased name (A-Z only) not yet taken, else the first
    /// free letter (a typecode with no letter left has no work variables). On set.mm: `W` for
    /// `wff`, `S` for `setvar`, `C` for `class`.
    pub fn derive(database: &Database) -> Self {
        let mut order: Vec<TypeCode> = vec![];
        let nset = database.name_result();
        for sref in database.statements() {
            if sref.statement_type() == StatementType::Floating {
                if let Some(symbol) = nset.lookup_symbol(sref.math_at(0).slice) {
                    if !order.contains(&symbol.atom) {
                        order.push(symbol.atom);
                    }
                }
            }
        }
        let mut typecodes: BTreeMap<char, TypeCode> = BTreeMap::new();
        for typecode in order {
            let name = as_str(nset.atom_name(typecode)).to_uppercase();
            let own = name.chars().filter(char::is_ascii_uppercase).find(|c| !typecodes.contains_key(c));
            if let Some(letter) = own.or_else(|| ('A'..='Z').find(|c| !typecodes.contains_key(c))) {
                typecodes.insert(letter, typecode);
            }
        }
        Letters { typecodes }
    }

    /// A table given by letter and typecode name. Each letter must be an uppercase letter, and
    /// each typecode one of the database's.
    pub fn from_names(database: &Database, table: &BTreeMap<char, String>) -> Result<Self, String> {
        let nset = database.name_result();
        let mut typecodes = BTreeMap::new();
        for (letter, name) in table {
            if !letter.is_ascii_uppercase() {
                return Err(format!("the work variable letter {:?} is not an uppercase letter", letter));
            }
            let symbol = nset.lookup_symbol(name.as_bytes()).ok_or_else(|| format!("unknown typecode {}", name))?;
            typecodes.insert(*letter, symbol.atom);
        }
        Ok(Letters { typecodes })
    }

    /// The typecode of a letter.
    pub fn typecode(&self, letter: char) -> Option<TypeCode> {
        self.typecodes.get(&letter).copied()
    }

    /// The letter of a typecode (the first, if the table gives several).
    pub fn letter(&self, typecode: TypeCode) -> Option<char> {
        self.typecodes.iter().find(|(_, t)| **t == typecode).map(|(l, _)| *l)
    }

    /// The letters and their typecodes.
    pub fn entries(&self) -> impl Iterator<Item = (char, TypeCode)> + '_ {
        self.typecodes.iter().map(|(l, t)| (*l, *t))
    }
}
