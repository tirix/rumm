use metamath_rs::as_str;
use crate::lang::{instance_of, instantiate, unify, Conversions, DisplayPair, Instance, Subst, Term, Var, VarMap};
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
use std::collections::BTreeSet;

/// Generic trait for finding a theorem among all database statements to prove the goal.
trait FilterFind {
    fn filter(&self, is_axiom: bool, label: &[u8]) -> bool;
}

impl dyn FilterFind {
    fn find(&self, context: &mut Context, tactics1: &TacticsExpression, formula: &FormulaExpression, tactics2: &TacticsExpression) -> TacticsResult<Proved> {
        let target = formula.evaluate(context)?.substitute(context.variables());
        context.enter(format_args!("Find {}", context.show(&target)));
        for (label, hyp) in context.clone().hypotheses().iter() {
            let hyp = context.instantiate(hyp);
            context.message(format_args!("Trying {}", context.show(&hyp)));
            if let Ok(step) = self.check_match(context, &target, &hyp, tactics2, |_map| {
                Ok((ProofStep::hyp(*label, hyp.clone()), context.subst().clone()))
            }) {
                context.exit(format_args!("Matched hypothesis {}", context.show(&hyp)));
                return Ok(step);
            }
        }
        for (hyp, step) in context.clone().subgoals().iter() {
            let hyp = context.instantiate(hyp);
            context.message(format_args!("Trying {}", context.show(&hyp)));
            if let Ok(step) = self.check_match(context, &target, &hyp, tactics2, |_map| {
                Ok((step.clone(), context.subst().clone()))
            }) {
                context.exit(format_args!("Matched subgoal {}", context.show(&hyp)));
                return Ok(step);
            }
        }
        for (label, _, _) in context.clone().statements(|is_axiom, label| self.filter(is_axiom, label)) {
            let Some((statement, hyps)) = context.statement_terms(label) else { continue };
            if let Ok(step) = self.check_match(context, &target, &statement, &tactics2, |map| {
                context.message(format_args!("Found match with {}", DisplayPair(&label, &context.db)));
                let checked: Instance = instance_of(map).into_iter().map(|(l, t)| (l, t.substitute(context.variables()))).collect();
                context.db.check_distinct_terms(context.dv_theorem(), label, &checked, &mut BTreeSet::new())?;
                let mut substeps = vec![];
                let mut failed = false;
                let mut known = context.subst().clone();
                for (_hyp_label, hypothesis) in hyps.iter() {
                    let sub_goal = hypothesis.substitute(map).rigid();
                    let mut sub_context = context.with_goal_in(sub_goal, known.clone()).with_variables(map);
                    if let Ok((sub_step, next)) = tactics1.execute(&mut sub_context) {
                        substeps.push(sub_step);
                        known = next;
                    } else {
                        failed = true;
                    }
                }
                if failed { return Err(TacticsError::NoMatchFound); };
                context.message("Unification success");
                let subgoal = statement.substitute(map).rigid();
                context.message(format_args!("  subgoal = {}", context.show(&subgoal)));
                // The instance of the statement which gives the subgoal.
                let mut subgoal_map = VarMap::new();
                if !subgoal.match_model(&statement, &mut subgoal_map) {
                    return Err(TacticsError::UnificationFailed);
                }
                let instance = instance_of(&subgoal_map);
                let checked: Instance = instance.iter().map(|(l, t)| (*l, t.substitute(context.variables()))).collect();
                context.db.check_distinct_terms(context.dv_theorem(), label, &checked, &mut BTreeSet::new())?;
                Ok((ProofStep::apply(label, substeps.into_boxed_slice(), subgoal, Box::new(instance)), known))
            }) {
                context.exit("Find Successful!");
                return Ok(step);
            }
        }
        context.exit("Find: No match found");
        Err(TacticsError::NoMatchFound)
    }

    /// Matches the target with the statement, as `Formula::unify` either way: the variables of
    /// the statement bound to the parts of the target, else those of the target bound to the
    /// parts of the statement, as long as the target then is the statement. When neither is
    /// enough (the target has metavariables where the statement has structure, and structure
    /// where the statement has variables), both are bound at once.
    fn unify_either_way(target: &Term, statement: &Term, conversions: &Conversions) -> std::result::Result<VarMap, TacticsError> {
        let mut map = VarMap::new();
        if target.match_model(statement, &mut map) {
            return Ok(map);
        }
        let mut map = VarMap::new();
        if statement.match_model(target, &mut map) && target.substitute(&map).same(statement) {
            return Ok(map);
        }
        Self::unify_both_ways(target, statement, conversions)
    }

    /// Unifies the target with the statement, the variables of the statement and the work
    /// variables of the target bound together; each binding is given fully resolved.
    fn unify_both_ways(target: &Term, statement: &Term, conversions: &Conversions) -> std::result::Result<VarMap, TacticsError> {
        let subst = unify(target, statement, &Subst::default(), conversions).map_err(|_| TacticsError::UnificationFailed)?;
        let mut map = VarMap::new();
        let mut labels = vec![];
        statement.variables(&mut labels);
        for label in labels {
            let value = instantiate(&Term::Model(label), &subst);
            if !value.same(&Term::Model(label)) {
                map.insert(Var::Label(label), value);
            }
        }
        let mut works = vec![];
        target.work_variables(&mut works);
        for (id, typecode) in works {
            let work = Term::Work { id, typecode };
            let value = instantiate(&work, &subst);
            if value != work {
                map.insert(Var::Work(id), value);
            }
        }
        Ok(map)
    }

    fn check_match<F>(&self, context: &Context, target: &Term, statement: &Term, tactics2: &TacticsExpression, make_proof_step: F) -> TacticsResult<Proved>
        where F: Fn(&VarMap) -> TacticsResult<Proved> {
        let map = Self::unify_either_way(target, statement, context.conversions())?;
        let (step1, subst1) = make_proof_step(&map)?;
        let mut context2 = context.with_variables(&map).with_subst(subst1);
        context2.add_subgoal(step1.result().clone(), step1);
        Ok(tactics2.execute(&mut context2)?)
    }
}

pub struct Find {
    tactics1: TacticsExpression,
    formula: FormulaExpression,
    tactics2: TacticsExpression,
}

impl Display for Find {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("{ Find \n")?;
        self.tactics1.format(fmt, db)?;
        self.formula.format(fmt, db)?;
        self.tactics2.format(fmt, db)?;
        fmt.write_str("}\n")
    }
}

impl Parse for Find {
    fn parse(parser: &mut Parser) -> Result<Self> {
        let tactics1 = parser.parse_tactics()?;
        let formula = FormulaExpression::parse(parser)?;
        let tactics2 = parser.parse_tactics()?;
        parser.parse_curly_bracket_close()?;
        Ok(Find {
            tactics1,
            formula,
            tactics2,
        })
    }
}

impl FilterFind for Find {
    fn filter(&self, _is_axiom: bool, _label: &[u8]) -> bool {
        true // No filtering
    }
}

impl Tactics for Find {
    fn get_name(&self) -> String {
        "find".to_string()
    }

    fn get_desc(&self) -> String {
        "A tactics which searches for a theorem matching the given formula.".to_string()
    }
    
    fn execute(&self, context: &mut Context) -> TacticsResult<Proved> {
        <dyn FilterFind>::find(self, context, &self.tactics1, &self.formula, &self.tactics2)
    }
}

/// A tactics which finds a definition to prove the goal.
///
pub struct FindDf {
    tactics1: TacticsExpression,
    formula: FormulaExpression,
    tactics2: TacticsExpression,
}

impl Display for FindDf {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("{ FindDf \n")?;
        self.tactics1.format(fmt, db)?;
        self.formula.format(fmt, db)?;
        self.tactics2.format(fmt, db)?;
        fmt.write_str("}\n")
    }
}

impl Parse for FindDf {
    fn parse(parser: &mut Parser) -> Result<Self> {
        let tactics1 = parser.parse_tactics()?;
        let formula = FormulaExpression::parse(parser)?;
        let tactics2 = parser.parse_tactics()?;
        parser.parse_curly_bracket_close()?;
        Ok(FindDf {
            tactics1,
            formula,
            tactics2,
        })
    }
}

impl FilterFind for FindDf {
    fn filter(&self, is_axiom: bool, label: &[u8]) -> bool {
        is_axiom && as_str(label).starts_with("df-")
    }
}

impl Tactics for FindDf {
    fn get_name(&self) -> String {
        "finddf".to_string()
    }

    fn get_desc(&self) -> String {
        "A tactics which searches for a definition matching the given formula.".to_string()
    }
    
    fn execute(&self, context: &mut Context) -> TacticsResult<Proved> {
        <dyn FilterFind>::find(self, context, &self.tactics1, &self.formula, &self.tactics2)
    }
}
