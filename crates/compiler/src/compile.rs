use chumsky::{
    input::{Stream, ValueInput},
    prelude::*,
};
use logos::Logos;
use oryn_machine::Instruction;

use crate::{error::SyntaxError, lexer::Token};

/// An integer expression parsed from Oryn source.
#[derive(Debug)]
pub enum Expr {
    Int(i64),
    Chain {
        first: Box<Expr>,
        rest: Vec<(Operator, Expr)>,
    },
}

impl Expr {
    fn chain((first, rest): (Self, Vec<(Operator, Self)>)) -> Self {
        if rest.is_empty() {
            first
        } else {
            Self::Chain {
                first: Box::new(first),
                rest,
            }
        }
    }
}

/// An arithmetic operator between two expressions.
#[derive(Debug, Clone, Copy)]
pub enum Operator {
    Add,
    Sub,
    Mul,
    Div,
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
                    Operator::Mul => Instruction::MulInt,
                    Operator::Div => Instruction::DivInt,
                });
            }
        }
    }
}

fn parse_expression(source: &str) -> Result<Expr, Vec<SyntaxError>> {
    let tokens = Token::lexer(source).spanned().map(|(token, span)| {
        let token = token.unwrap_or_else(|_| Token::Invalid(&source[span.clone()]));
        (token, SimpleSpan::from(span))
    });
    let end = SimpleSpan::from(source.len()..source.len());
    let input = Stream::from_iter(tokens).map(end, |(token, span)| (token, span));

    expression().parse(input).into_result().map_err(|errors| {
        errors
            .into_iter()
            .map(|error| SyntaxError {
                span: error.span().into_range(),
                message: error.reason().to_string(),
            })
            .collect()
    })
}

fn expression<'src, I>() -> impl Parser<'src, I, Expr, extra::Err<Rich<'src, Token<'src>>>>
where
    I: ValueInput<'src, Token = Token<'src>, Span = SimpleSpan>,
{
    recursive(|expr| {
        let integer = select! { Token::Int(digits) => digits }
            .labelled("integer literal")
            .try_map(|digits: &str, span| {
                digits.parse::<i64>().map(Expr::Int).map_err(|_| {
                    Rich::custom(
                        span,
                        "integer literal is out of range for a signed 64-bit integer",
                    )
                })
            });

        let atom = integer.or(expr.delimited_by(just(Token::LeftParen), just(Token::RightParen)));

        let multiply_or_divide = choice((
            just(Token::Star).to(Operator::Mul),
            just(Token::Slash).to(Operator::Div),
        ));
        let product = atom
            .clone()
            .then(multiply_or_divide.then(atom).repeated().collect::<Vec<_>>())
            .map(Expr::chain);

        let add_or_subtract = choice((
            just(Token::Plus).to(Operator::Add),
            just(Token::Minus).to(Operator::Sub),
        ));

        product
            .clone()
            .then(add_or_subtract.then(product).repeated().collect::<Vec<_>>())
            .map(Expr::chain)
    })
}
