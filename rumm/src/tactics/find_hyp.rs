use crate::lang::{Term, VarMap};
use crate::lang::FormulaExpression;
use crate::lang::TacticsExpression;
use crate::context::Context;
use crate::error::Result;
use crate::lang::ProofStep;
use crate::lang::{Db, Display};
use crate::parser::{Parse, Parser};
use crate::tactics::Tactics;
use crate::tactics::TacticsError;
use crate::tactics::{Proved, TacticsResult};
use core::fmt::Formatter;


/// A tactics which matches the goal with a hypothesis.
///
pub struct FindHyp {
    formula: FormulaExpression,
    tactics: TacticsExpression,
}

impl Display for FindHyp {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("{ Find! \n")?;
        self.formula.format(fmt, db)?;
        self.tactics.format(fmt, db)?;
        fmt.write_str("}\n")
    }
}

impl Parse for FindHyp {
    fn parse(parser: &mut Parser) -> Result<Self> {
        let formula = FormulaExpression::parse(parser)?;
        let tactics = parser.parse_tactics()?;
        parser.parse_curly_bracket_close()?;
        Ok(FindHyp {
            formula,
            tactics,
        })
    }
}

impl Tactics for FindHyp {
    fn get_name(&self) -> String {
        "find!".to_string()
    }

    fn get_desc(&self) -> String {
        "A tactics which searches for a hypothesis matching the given formula.".to_string()
    }

    fn execute(&self, context: &mut Context) -> TacticsResult<Proved> {
        let target = self.formula.evaluate(context)?.substitute(context.variables());
        context.enter(format_args!("Find! {}", context.show(&target)));
        for (label, hyp) in context.clone().hypotheses().iter() {
            let hyp = context.instantiate(hyp);
            context.message(format_args!("Trying {}", context.show(&hyp)));
            match self.check_match(context, &target, &hyp, |_map| {
                Ok((ProofStep::hyp(*label, hyp.clone()), context.subst().clone()))
            }) {
                Ok(step) => {
                    context.exit(format_args!("Matched hypothesis {}", context.show(&hyp)));
                    return Ok(step);
                },
                Err(e) => {
                    context.message(format_args!("{:?}", e));
                },
            }
        }
        for (hyp, step) in context.clone().subgoals().iter() {
            let hyp = context.instantiate(hyp);
            context.message(format_args!("Trying {}", context.show(&hyp)));
            match self.check_match(context, &target, &hyp, |_map| {
                Ok((step.clone(), context.subst().clone()))
            }) {
                Ok(step) => {
                    context.exit(format_args!("Matched subgoal {}", context.show(&hyp)));
                    return Ok(step);
                },
                Err(e) => {
                    context.message(format_args!("{:?}", e));
                },
            }
        }
        context.exit("Find: No match found");
        Err(TacticsError::NoMatchFound)
    }
}

impl FindHyp {
    /// The variables of the target not in scope are bound to the parts of the hypothesis they
    /// face (as `Formula::unify`), and are in scope for the tactics.
    fn check_match<F>(&self, context: &Context, target: &Term, hypothesis: &Term, make_proof_step: F) -> TacticsResult<Proved>
        where F: Fn(&VarMap) -> TacticsResult<Proved> {
        let mut map = VarMap::new();
        if !hypothesis.match_model(target, &mut map) {
            return Err(TacticsError::UnificationFailed);
        }
        let (step1, subst1) = make_proof_step(&map)?;
        let mut context2 = context.with_variables(&map).with_subst(subst1);
        context2.add_subgoal(step1.result().clone(), step1);
        Ok(self.tactics.execute(&mut context2)?)
    }
}
