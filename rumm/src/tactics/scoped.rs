use crate::context::Context;
use crate::error::{Error, Result};
use crate::lang::{Db, Display, VarMap};
use crate::parser::{Parse, Parser};
use crate::tactics::Tactics;
use crate::tactics::{Proved, TacticsResult};
use core::fmt::Formatter;
use std::sync::Arc;

/// A tactics given as an argument of a `use`, with the work variables bound where it is
/// written (by the `match` and `find` around the `use`): it runs with them in scope, in the
/// called tactics which has none of them. Never written in a script.
pub struct Scoped {
    tactics: Arc<dyn Tactics>,
    variables: VarMap,
}

impl Scoped {
    /// `tactics`, which runs with `variables` in scope; `tactics` itself when there are none.
    pub fn wrap(tactics: Arc<dyn Tactics>, variables: &VarMap) -> Arc<dyn Tactics> {
        if variables.is_empty() {
            tactics
        } else {
            Arc::new(Scoped { tactics, variables: variables.clone() })
        }
    }
}

impl Parse for Scoped {
    fn parse(parser: &mut Parser) -> Result<Self> {
        Err(Error::UnknownTacticsName(parser.location(), "scoped".to_string()))
    }
}

impl Display for Scoped {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        self.tactics.format(fmt, db)
    }
}

impl Tactics for Scoped {
    fn get_name(&self) -> String {
        self.tactics.get_name()
    }

    fn get_desc(&self) -> String {
        self.tactics.get_desc()
    }

    fn execute(&self, context: &mut Context) -> TacticsResult<Proved> {
        let mut scoped = context.with_scope(&self.variables);
        self.tactics.execute(&mut scoped)
    }
}
