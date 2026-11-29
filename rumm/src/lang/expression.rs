use crate::parser::FormulaOrSubstitutionListId;
use crate::parser::OptionalTactics;
use std::sync::Arc;
use crate::tactics::Tactics;
use crate::error::Result;
use crate::parser::Parser;
use crate::parser::Parse;
use crate::parser::Token;
use crate::tactics::{TacticsError, TacticsResult};
use crate::context::Context;
use metamath_rs::Label;
use crate::lang::{Db, Display, Term, Var, VarMap};
use core::fmt::Formatter;

/// An expression evaluating to a formula
pub enum FormulaExpression {
    Goal,
    Formula(Term),
    Variable(String),
    Statement(StatementExpression),
    DirectSubstitution(Term, Box<FormulaExpression>, Box<FormulaExpression>),
    ListSubstitution(String, Box<FormulaExpression>),
}

impl Display for FormulaExpression {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        match self {
            FormulaExpression::Goal => fmt.write_str("goal"),
            FormulaExpression::Formula(f) => fmt.write_fmt(format_args!("$ {} $", db.term_text(f, &mut |id, _| format!("&{}", id)))),
            FormulaExpression::Variable(id) => fmt.write_str(id),
            FormulaExpression::Statement(l) => {
                l.format(fmt, db)?;
                fmt.write_str("statement")
            },
            FormulaExpression::DirectSubstitution(what, with, in_expr) => {
                fmt.write_str("s/")?;
                fmt.write_str(&db.term_text(what, &mut |id, _| format!("&{}", id)))?;
                fmt.write_str("/")?;
                with.format(fmt, db)?;
                fmt.write_str("/")?;
                in_expr.format(fmt, db)
            }
            FormulaExpression::ListSubstitution(id, in_expr) => {
                fmt.write_fmt(format_args!("s/ *{id} /"))?;
                in_expr.format(fmt, db)
            }
        }
    }
}

impl Parse for FormulaExpression {
    fn parse(parser: &mut Parser) -> Result<Self> {
        match parser.next_token() {
            Some(Token::FormulaStart) => Ok(FormulaExpression::Formula(parser.parse_mm_term()?)),
            Some(Token::GoalKeyword) => Ok(FormulaExpression::Goal),
            Some(Token::StatementKeyword) => Ok(FormulaExpression::Statement(StatementExpression::parse(parser)?)),
    		Some(Token::FormulaIdentifier(id)) => Ok(FormulaExpression::Variable(id)),
            Some(Token::BeginSubstitutionKeyword) => {
                match parser.parse_formula_or_substvar()? {
                    FormulaOrSubstitutionListId::Formula(substitute_what) => {
                        parser.parse_token(Token::SubstitutionKeyword)?;
                        let substitute_with = parser.parse_formula_expression()?;
                        parser.parse_token(Token::SubstitutionKeyword)?;
                        let substitute_in = parser.parse_formula_expression()?;
                        Ok(FormulaExpression::DirectSubstitution(substitute_what, Box::new(substitute_with), Box::new(substitute_in)))
                    },
                    FormulaOrSubstitutionListId::SubstitutionListIdentifier(id) => {
                        parser.parse_token(Token::SubstitutionKeyword)?;
                        let substitute_in = parser.parse_formula_expression()?;
                        Ok(FormulaExpression::ListSubstitution(id, Box::new(substitute_in)))
                    }
                }
            },
            Some(token) => Err(parser.parse_error(
                "A match target, either a formula, the 'goal keyword, or a label statement'.",
                token,
            ).into()),
            None => Err(parser.unexpected_end_of_file(
                "A match target, either a formula, the 'goal keyword, or a label statement'.",
            ).into()),
        }
	}
}

impl FormulaExpression {
    /// The term of the expression. The goal is given with the bindings of the context resolved;
    /// the formulas of the script are as written (the caller substitutes the matches in scope).
    pub fn evaluate(&self, context: &Context) -> TacticsResult<Term> {
        let vars = context.variables();
        match self {
            FormulaExpression::Statement(e) => {
                let label = e.evaluate(context)?;
                let conclusion = context.db.get_theorem_formulas(label).ok_or(TacticsError::UnknownLabel(label))?.0;
                Ok(context.term_of(&conclusion))
            }
            FormulaExpression::Goal => Ok(context.goal_term()),
            FormulaExpression::Formula(f) => Ok(f.clone()),
            FormulaExpression::Variable(id) => context.get_formula_variable(id.to_string()).ok_or(TacticsError::UnknownFormulaVariable(id.to_string())),
            FormulaExpression::DirectSubstitution(what, with, in_expr) => Ok(in_expr
                .evaluate(context)?
                .substitute(vars)
                .replace(&what.substitute(vars), &with.evaluate(context)?.substitute(vars))),
            FormulaExpression::ListSubstitution(id, in_expr) => Ok(in_expr.evaluate(context)?.substitute(vars).substitute(
                context
                    .get_substitution_variable(id.to_string())
                    .ok_or(TacticsError::UnknownSubstitutionVariable(id.to_string()))?,
            )),
        }
    }
}

/// An expression evaluating to a tactics
pub enum TacticsExpression {
    Constant(Arc<dyn Tactics>),
    Variable(String),
}

impl Display for TacticsExpression {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        match self {
            TacticsExpression::Constant(t) => t.format(fmt, db),
            TacticsExpression::Variable(id) => fmt.write_str(id),
        }
    }
}

impl TacticsExpression {
	pub fn cst(tactics: Arc<dyn Tactics>) -> Result<OptionalTactics> {
		Ok(OptionalTactics::Some(TacticsExpression::Constant(tactics)))
	}

	pub fn evaluate(&self, context: &Context) -> TacticsResult<Arc<dyn Tactics>> {
		match self {
			TacticsExpression::Constant(t) => Ok(t.clone()),
			TacticsExpression::Variable(id) => context.get_tactics_variable(id.to_string()).ok_or(TacticsError::UnknownTacticsVariable(id.to_string())),
		}
	}

	pub fn execute(&self, context: &mut Context) -> TacticsResult<crate::tactics::Proved> {
		context.check_depth()?;
		self.evaluate(&context)?.execute(context)
	}
}

/// An expression evaluating to a statement
pub enum StatementExpression {
    Constant(Label),
    Variable(String),
}

impl Display for StatementExpression {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        match self {
            StatementExpression::Constant(l) => l.format(fmt, db),
            StatementExpression::Variable(id) => fmt.write_str(id),
        }
    }
}

impl Parse for StatementExpression {
    fn parse(parser: &mut Parser) -> Result<Self> {
    	match parser.next_token() {
    		Some(Token::TheoremLabel(name)) => Ok(StatementExpression::Constant(parser.get_theorem_label(name)?)),
    		Some(Token::TheoremIdentifier(id)) => Ok(StatementExpression::Variable(id)),
            Some(token) => Err(parser.parse_error("A statement expression", token).into()),
            None => Err(parser.unexpected_end_of_file("A statement expression").into()),
    	}
    }
}

impl StatementExpression {
	pub fn evaluate(&self, context: &Context) -> TacticsResult<Label> {
		match self {
			StatementExpression::Constant(l) => Ok(*l),
			StatementExpression::Variable(id) => context.get_label_variable(id.to_string()).ok_or(TacticsError::UnknownLabelVariable(id.to_string())),
		}
	}
}

// An expression evaluating to a list of substitutions
#[derive(Default)]
pub struct SubstitutionListExpression {
    list: Vec<SubstitutionExpression>,
}

pub enum SubstitutionExpression {
    Constant((Label, FormulaExpression)),
    Variable(String),
}

impl Display for SubstitutionListExpression {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        for subst in &self.list {
            match subst {
                SubstitutionExpression::Constant((l, f)) => {
                    l.format(fmt, db)?; 
                    fmt.write_str(" ")?; 
                    f.format(fmt, db)?;
                },
                SubstitutionExpression::Variable(id) => fmt.write_str(&id)?,
            }
        }
        Ok(())
    }
}

impl Parse for SubstitutionListExpression {
    fn parse(parser: &mut Parser) -> Result<Self> {
        let mut list = vec![];
        while let Some(subst) = parser.parse_substitution_expression()? {
            list.push(subst);
        }
        Ok(Self{list})
    }
}

impl SubstitutionListExpression {
    /// The substitutions of the list, by `$f` label, each term of the typecode of its variable
    /// (converted if the grammar allows, as `setvar` to `class`).
	pub fn evaluate(&self, context: &Context) -> TacticsResult<VarMap> {
        let mut subst = VarMap::new();
        for s in &self.list {
            match s {
                SubstitutionExpression::Constant((l, f)) => {
                    let term = f.evaluate(context)?;
                    subst.insert(Var::Label(*l), context.db.ensure_term_type(term, *l, context.conversions())?);
                }
                SubstitutionExpression::Variable(id) => {
                    let list = context.get_substitution_variable(id.to_string()).ok_or(TacticsError::UnknownSubstitutionVariable(id.to_string()))?;
                    for (var, term) in list {
                        subst.insert(*var, term.clone());
                    }
                }
            }
        }
        TacticsResult::Ok(subst)
	}
}

///
pub enum Expression {
	Formula(FormulaExpression),
	Statement(StatementExpression),
	Tactics(TacticsExpression),
    SubstitutionList(SubstitutionListExpression),
}

impl Expression {
	pub fn tactics(tactics: Arc<dyn Tactics>) -> Result<Option<Expression>> {
		Ok(Some(Expression::Tactics(TacticsExpression::Constant(tactics))))
	}
}