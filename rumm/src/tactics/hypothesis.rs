use crate::context::Context;
use crate::error::Result;
use crate::lang::ProofStep;
use crate::lang::{Db, Display};
use crate::parser::{Parse, Parser};
use crate::tactics::Tactics;
use crate::tactics::TacticsError;
use crate::tactics::TacticsResult;
use core::fmt::Formatter;
use crate::lang::unify;
use crate::tactics::Proved;

/// A tactics which matches the goal with one of the hypothesis, or a zero-hypothesis theorem or axiom
///
#[derive(Debug)]
pub struct Hypothesis;

impl Parse for Hypothesis {
    fn parse(parser: &mut Parser) -> Result<Self> {
        parser.parse_curly_bracket_close()?;
        Ok(Hypothesis {})
    }
}

impl Display for Hypothesis {
    fn format(&self, fmt: &mut Formatter, _db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("!")
    }
}

impl Tactics for Hypothesis {
    fn get_name(&self) -> String {
        "!".to_string()
    }

    fn get_desc(&self) -> String {
        "A tactics which matches the goal with one of the hypothesis.".to_string()
    }

    fn execute(&self, context: &mut Context) -> TacticsResult<Proved> {
        context.enter("!");
        let goal = context.instantiate(context.goal());
        for (label, hyp) in context.hypotheses().iter() {
            if goal.same(&context.instantiate(hyp)) {
                context.exit("Matched hypothesis!");
                return Ok((ProofStep::hyp(*label, context.goal().clone()), context.subst().clone()));
            }
        }
        for (hyp, step) in context.subgoals().iter() {
            if goal.same(&context.instantiate(hyp)) {
                context.exit("Matched subgoal!");
                return Ok((step.clone(), context.subst().clone()));
            }
        }
        // A goal with work variables may become a hypothesis by binding them.
        if goal.has_work() {
            for (label, hyp) in context.hypotheses().iter() {
                if let Ok(subst) = unify(&goal, hyp, context.subst(), context.conversions()) {
                    context.exit("Matched hypothesis, binding work variables");
                    return Ok((ProofStep::hyp(*label, hyp.clone()), subst));
                }
            }
            for (hyp, step) in context.subgoals().iter() {
                if let Ok(subst) = unify(&goal, hyp, context.subst(), context.conversions()) {
                    context.exit("Matched subgoal, binding work variables");
                    return Ok((step.clone(), subst));
                }
            }
        }
        context.exit("Hypothesis failed");
        Err(TacticsError::NoMatchFound)
    }
}
