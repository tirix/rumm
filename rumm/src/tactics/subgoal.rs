use crate::lang::{TacticsExpression, FormulaExpression};
use crate::context::Context;
use crate::error::Result;
use crate::lang::{Db, Display};
use crate::parser::{Parse, Parser};
use crate::tactics::Tactics;

use crate::tactics::{Proved, TacticsResult};
use core::fmt::Formatter;

/// A tactics which first solves subgoal,
/// then provides that subgoal as part of the proven statements for the subsequent part of the proof.
///
pub struct Subgoal {
    tactics1: TacticsExpression,
    subgoal: FormulaExpression,
    tactics2: TacticsExpression,
}

impl Parse for Subgoal {
    fn parse(parser: &mut Parser) -> Result<Self> {
        let tactics1 = parser.parse_tactics()?;
        let subgoal = parser.parse_formula_expression()?;
        let tactics2 = parser.parse_tactics()?;
        parser.parse_curly_bracket_close()?;
        Ok(Subgoal {
            tactics1,
            subgoal,
            tactics2,
        })
    }
}

impl Display for Subgoal {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("{ Subgoal \n")?;
        self.tactics1.format(fmt, db)?;
        self.subgoal.format(fmt, db)?;
        self.tactics2.format(fmt, db)?;
        fmt.write_str("}\n")
    }
}

impl Tactics for Subgoal {
    fn get_name(&self) -> String {
        "subgoal".to_string()
    }

    fn get_desc(&self) -> String {
        "A tactics which allows to insert a subgoal, prove it or assume it, and then move forward with the rest of the proof.".to_string()
    }

    fn execute(&self, context: &mut Context) -> TacticsResult<Proved> {
        context.enter("Subgoal");
        let subgoal = self.subgoal.evaluate(context)?.substitute(context.variables());
        let mut context1 = context.with_goal(subgoal.clone());
        match self.tactics1.execute(&mut context1) {
            Ok((step1, subst1)) => {
                // The rest of the proof runs under what proving the subgoal bound: a work variable
                // fixed there is bound in the goal and in the subgoal `!` may cite.
                context.add_subgoal(subgoal, step1);
                let mut context2 = context.with_subst(subst1);
                let res = self.tactics2.execute(&mut context2);
                context.exit("Subgoal complete");
                res
            },
            Err(e) => {
                context.exit("-- Subgoal failed --");
                Err(e)
            }
        }
    }
}
