use chumsky::prelude::*;
use oryn_machine::Instruction;

use crate::error::SyntaxError;

/// An integer expression parsed from Oryn source.
#[derive(Debug)]
pub enum Expr {
    Int(i64),
    Chain {
        first: Box<Expr>,
        rest: Vec<(Operator, Expr)>,
    },
}

/// An arithmetic operator between two expressions.
#[derive(Debug, Clone, Copy)]
pub enum Operator {
    Add,
    Sub,
}

/// Compiles a single expression into bytecode that returns its value.
pub fn compile(source: &str) -> Result<Vec<Instruction>, Vec<SyntaxError>> {
    let expr = parse_expression(source)?;

    let mut instructions = Vec::new();
    emit(expr, &mut instructions);

    instructions.push(Instruction::Return);

    Ok(instructions)
}

fn emit(expr: Expr, instructions: &mut Vec<Instruction>) {
    match expr {
        Expr::Int(value) => instructions.push(Instruction::PushInt(value)),
        Expr::Chain { first, rest } => {
            emit(*first, instructions);
            for (operator, operand) in rest {
                emit(operand, instructions);

                instructions.push(match operator {
                    Operator::Add => Instruction::AddInt,
                    Operator::Sub => Instruction::SubInt,
                });
            }
        }
    }
}

fn parse_expression(source: &str) -> Result<Expr, Vec<SyntaxError>> {
    expression().parse(source).into_result().map_err(|errors| {
        errors
            .into_iter()
            .map(|error| SyntaxError {
                span: error.span().into_range(),
                message: error.reason().to_string(),
            })
            .collect()
    })
}

fn expression<'src>() -> impl Parser<'src, &'src str, Expr, extra::Err<Rich<'src, char>>> {
    recursive(|expr| {
        let integer = text::int(10)
            .labelled("integer literal")
            .try_map(|digits: &str, span| {
                digits.parse::<i64>().map(Expr::Int).map_err(|_| {
                    Rich::custom(
                        span,
                        "integer literal is out of range for a signed 64-bit integer",
                    )
                })
            });

        let atom = integer
            .or(expr.delimited_by(just('(').padded(), just(')').padded()))
            .padded();

        let operator = choice((just('+').to(Operator::Add), just('-').to(Operator::Sub))).padded();

        atom.clone()
            .then(operator.then(atom).repeated().collect::<Vec<_>>())
            .map(|(first, rest)| {
                if rest.is_empty() {
                    first
                } else {
                    Expr::Chain {
                        first: Box::new(first),
                        rest,
                    }
                }
            })
    })
}
