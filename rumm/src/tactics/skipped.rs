use crate::context::Context;
use crate::error::Result;
use crate::lang::{Db, Display, ProofStep};
use crate::parser::{Parse, Parser};
use crate::tactics::Tactics;
use crate::tactics::TacticsError;
use crate::tactics::{Proved, TacticsResult};
use core::fmt::Formatter;

/// A special tactics, representing a proof not completed yet, marked by a question mark.
///
#[derive(Debug)]
pub struct Skipped;

impl Parse for Skipped {
    fn parse(parser: &mut Parser) -> Result<Self> {
        parser.parse_curly_bracket_close()?;
        Ok(Skipped {})
    }
}

impl Display for Skipped {
    fn format(&self, fmt: &mut Formatter, _db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("?")
    }
}

impl Tactics for Skipped {
    fn get_name(&self) -> String {
        "?".to_string()
    }

    fn get_desc(&self) -> String {
        "The \"to do\" tactics, leaving the goal unproven and filling in the Metamath proof with an incomplete, question mark proof.".to_string()
    }

    fn execute(&self, context: &mut Context) -> TacticsResult<Proved> {
        context.enter("Skip");
        if context.stepwise() {
            // A stepwise run keeps the goal as an open goal of the returned proof state.
            context.exit("Left open");
            return Ok((ProofStep::open(context.goal().clone(), None), context.subst().clone()));
        }
        context.exit("Skipped!");
        Err(TacticsError::Skipped)
    }
}
