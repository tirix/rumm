use crate::lang::TacticsExpression;
use crate::lang::{Term, VarMap};
use crate::lang::FormulaExpression;
use crate::context::Context;
use crate::error::Result;
use crate::lang::{Db, Display};
use crate::parser::{Parse, Parser};
use crate::tactics::Tactics;
use crate::tactics::TacticsError;
use crate::tactics::{Proved, TacticsResult};
use core::fmt::Formatter;

/// A tactics which tries a list of tactics until one of them produces a proof.
///
pub struct Match {
    target: FormulaExpression,
    matches: Vec<(Term, TacticsExpression)>,
}

impl Display for Match {
    fn format(&self, fmt: &mut Formatter, db: &Db) -> std::result::Result<(), std::fmt::Error> {
        fmt.write_str("{ Match\n")?;
        self.target.format(fmt, db)?;
        for (f, t) in &self.matches {
            fmt.write_fmt(format_args!("$ {} $", db.term_text(f, &mut |id, _| format!("&{}", id))))?;
            t.format(fmt, db)?;
        }
        fmt.write_str("}\n")
    }
}

impl Parse for Match {
    fn parse(parser: &mut Parser) -> Result<Self> {
        let target = parser.parse_formula_expression()?;
        let mut matches = Vec::new();
        while let Some(f) = parser.parse_optional_formula()? {
            matches.push((f, parser.parse_tactics()?));
        }
        Ok(Match { target, matches })
    }
}

impl Tactics for Match {
    fn get_name(&self) -> String {
        "try".to_string()
    }

    fn get_desc(&self) -> String {
        "A tactics which tries a list of tactics until one of them produces a proof.".to_string()
    }

    fn execute(&self, context: &mut Context) -> TacticsResult<Proved> {
        context.enter("Match");
        let model = self.target.evaluate(&context)?.substitute(context.variables());
        context.message(format_args!("Target {}", context.show(&model)));
        for m in self.matches.iter() {
            let pattern = m.0.substitute(context.variables());
            context.message(format_args!("Trying {}", context.show(&pattern)));
            // The variables of the pattern which are not in scope (of the database, or work
            // variables) are bound to the parts of the target they face: they are in scope for
            // the arm. A failed arm returns no `Subst`, so it leaves nothing behind.
            let mut bound = VarMap::new();
            if model.match_model(&pattern, &mut bound) {
                context.message(format_args!("Matched {} with {}", context.show(&model), context.show(&pattern)));
                let mut sub_context = context.with_variables(&bound);
                match m.1.execute(&mut sub_context) {
                    Ok(step) => {
                        context.exit("Match successful");
                        return Ok(step);
                    },
                    Err(e) => {
                        context.message(format_args!("{:?}", e));
                    },
                }
            }
        }
        context.exit("-- Match failed --");
        Err(TacticsError::NoMatchFound)
    }
}
