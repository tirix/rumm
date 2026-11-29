use crate::lang::Expression;
use crate::tactics::{Scoped, Skipped, Tactics, TacticsError};
use crate::lang::TacticsExpression;
use crate::context::Context;
use crate::error::{Result, Error};
use crate::lang::ParameterDefinition;
use crate::lang::{Db, Display};
use crate::parser::{Parse, Parser, Token};
use crate::tactics::TacticsResult;
use core::fmt::Formatter;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct TacticsDict(Arc<HashMap<String, TacticsDefinition>>);

impl Display for TacticsDict {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        for t in self.0.values() {
            t.format(fmt, db)?;
        }
        Ok(())
    }
}

impl From<Vec<TacticsDefinition>> for TacticsDict {
    fn from(tactics_list: Vec<TacticsDefinition>) -> Self {
        let mut tactics_definitions = HashMap::new();
        for tactics_definition in tactics_list {
            tactics_definitions.insert(
                tactics_definition.name.as_str().to_string(),
                tactics_definition,
            );
        }
        Self(Arc::new(tactics_definitions))
    }
}

impl TacticsDict {
    pub fn get(&self, name: String) -> Option<&TacticsDefinition> {
        self.0.get(&name)
    }
}

pub struct TacticsDefinition {
    pub name: String,
    pub description: String,
    pub parameter_definition: Vec<ParameterDefinition>,
    tactics: TacticsExpression,
}

impl Display for TacticsDefinition {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("/**")?;
        fmt.write_str(&self.description)?;
        fmt.write_str("*/")?;
        fmt.write_str("tactics ")?;
        fmt.write_str(&self.name)?;
        self.tactics.format(fmt, db)?;
        Ok(())
    }
}

impl Parse for TacticsDefinition {
    fn parse(parser: &mut Parser) -> Result<Self> {
        let name = parser.parse_identifier()?;
        let description = parser
            .last_description()
            .unwrap_or_else(|| "* no description provided *".to_string());
        let mut parameter_definition = Vec::new();
        parser.parse_token(Token::ParensOpen)?;
        while let Some(parameter) = parser.parse_parameter_definition().map_err(|e| Error::TacticsParameterParseError(Box::new(e), name.clone()))? {
            parameter_definition.push(parameter);
        }
        // parse_parameter_definition returns None when it encounters the closing parens
        let tactics = parser.parse_tactics().map_err(|e| Error::TacticsParseError(Box::new(e), name.clone()))?;
        Ok(TacticsDefinition {
            name,
            description,
            parameter_definition,
            tactics,
        })
    }
}

impl TacticsDefinition {
    //	fn get_name(&self) -> String {
    //		self.name.clone()
    //	}
    //
    //	//fn arg_types(&self) ->
    //	fn get_desc(&self) -> String {
    //		self.description.clone()
    //	}
    //
    pub fn execute(&self, context: &mut Context) -> TacticsResult<crate::tactics::Proved> {
        self.tactics.execute(context)
    }

    /// Binds the arguments of a `use` call to the parameters of this tactics.
    ///
    /// More arguments than parameters is an error. Fewer is allowed: a parameter left out stays
    /// unbound, so in a batch run it fails where it is used, but in a stepwise run (see
    /// `Context::stepwise`) a tactics parameter left out is bound to `?`, leaving an open goal
    /// where it is reached. Other kinds of parameters left out stay unbound in both.
    ///
    /// The arguments are evaluated in `caller`, the context of the `use`: the work variables a
    /// `match` or `find` bound there (`&W1`) are replaced by what they hold, in a formula, in
    /// a substitution list and in a tactics (which runs with them in scope), before `context`,
    /// the context of the called tactics, which has none of them, gets the values.
    pub fn add_variables(&self, caller: &Context, context: &mut Context, parameters: &Vec<Expression>) -> TacticsResult<()> {
        if parameters.len() > self.parameter_definition.len() {
            Err(TacticsError::WrongParameterCount(self.parameter_definition.len(), parameters.len()))?
        }
        if context.stepwise() {
            for def in self.parameter_definition.iter().skip(parameters.len()) {
                if let ParameterDefinition::Tactics(id) = def {
                    context.add_tactics_variable(id.to_string(), Skipped {}.into_arc());
                }
            }
        }
        for (param, def) in parameters.iter().zip(self.parameter_definition.iter()) {
            // Set parameters as variables in the context...
            match (param, def) {
                (Expression::Tactics(t), ParameterDefinition::Tactics(id)) => {
                    let tactics = Scoped::wrap(t.evaluate(caller)?, caller.variables());
                    context.add_tactics_variable(id.to_string(), tactics);
                },
                (Expression::Statement(l), ParameterDefinition::Theorem(id)) => { context.add_label_variable(id.to_string(), l.evaluate(caller)?); },
                (Expression::Formula(f), ParameterDefinition::Formula(id)) => {
                    context.add_formula_variable(id.to_string(), f.evaluate(caller)?.substitute(caller.variables()));
                },
                (Expression::SubstitutionList(l), ParameterDefinition::SubstitutionList(id)) => {
                    let list = l.evaluate(caller)?.into_iter().map(|(var, term)| (var, term.substitute(caller.variables()))).collect();
                    context.add_substitution_variable(id.to_string(), list);
                },
                _ => Err(TacticsError::WrongParameterCount(self.parameter_definition.len(), parameters.len()))?
            }
        }
        Ok(())
    }
}
