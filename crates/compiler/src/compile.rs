use std::{collections::HashMap, ops::Range};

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
    Name {
        name: String,
        span: Range<usize>,
    },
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

/// A binary operator between two expressions.
#[derive(Debug, Clone, Copy)]
pub enum Operator {
    Add,
    Sub,
    Mul,
    Div,
    Gt,
    Lt,
    Eq,
}

struct Binding {
    name: String,
    span: Range<usize>,
    initializer: Expr,
}

type ParseError<'src> = extra::Err<Rich<'src, Token<'src>>>;

/// Compiles local bindings and an optional return statement into bytecode.
pub fn compile(source: &str) -> Result<Vec<Instruction>, Vec<SyntaxError>> {
    let (bindings, result) = parse_program(source)?;
    let mut locals = HashMap::new();
    let mut instructions = Vec::new();

    for binding in bindings {
        if locals.contains_key(&binding.name) {
            return Err(vec![SyntaxError {
                span: binding.span,
                message: format!("duplicate binding `{}`", binding.name),
            }]);
        }

        // A binding enters scope after its initializer has been compiled.
        emit(binding.initializer, &locals, &mut instructions).map_err(|error| vec![error])?;
        locals.insert(binding.name, locals.len());
        instructions.push(Instruction::BindLocal);
    }

    if let Some(result) = result {
        emit(result, &locals, &mut instructions).map_err(|error| vec![error])?;
        instructions.push(Instruction::Return);
    } else {
        instructions.push(Instruction::Halt);
    }

    Ok(instructions)
}

fn emit(
    expr: Expr,
    locals: &HashMap<String, usize>,
    instructions: &mut Vec<Instruction>,
) -> Result<(), SyntaxError> {
    match expr {
        Expr::Int(value) => instructions.push(Instruction::PushInt(value)),
        Expr::Name { name, span } => {
            let slot = locals.get(&name).ok_or_else(|| SyntaxError {
                span,
                message: format!("undefined name `{name}`"),
            })?;

            instructions.push(Instruction::LoadLocal(*slot));
        }
        Expr::Chain { first, rest } => {
            emit(*first, locals, instructions)?;
            for (operator, operand) in rest {
                emit(operand, locals, instructions)?;

                instructions.push(match operator {
                    Operator::Add => Instruction::AddInt,
                    Operator::Sub => Instruction::SubInt,
                    Operator::Mul => Instruction::MulInt,
                    Operator::Div => Instruction::DivInt,
                    Operator::Gt => Instruction::IntGt,
                    Operator::Lt => Instruction::IntLt,
                    Operator::Eq => Instruction::IntEq,
                });
            }
        }
    }
    Ok(())
}

fn parse_program(source: &str) -> Result<(Vec<Binding>, Option<Expr>), Vec<SyntaxError>> {
    let tokens = Token::lexer(source).spanned().map(|(token, span)| {
        let token = token.unwrap_or_else(|_| Token::Invalid(&source[span.clone()]));
        (token, SimpleSpan::from(span))
    });
    let end = SimpleSpan::from(source.len()..source.len());
    let input = Stream::from_iter(tokens).map(end, |(token, span)| (token, span));

    let binding = name()
        .then_ignore(just(Token::Bind))
        .then(expression())
        .then_ignore(just(Token::Semicolon))
        .map(|((name, span), initializer)| Binding {
            name,
            span,
            initializer,
        });
    let return_statement = just(Token::Return)
        .ignore_then(expression())
        .then_ignore(just(Token::Semicolon));
    let program = binding.repeated().collect().then(return_statement.or_not());

    program.parse(input).into_result().map_err(|errors| {
        errors
            .into_iter()
            .map(|error| SyntaxError {
                span: error.span().into_range(),
                message: error.reason().to_string(),
            })
            .collect()
    })
}

fn name<'src, I>() -> impl Parser<'src, I, (String, Range<usize>), ParseError<'src>> + Clone
where
    I: ValueInput<'src, Token = Token<'src>, Span = SimpleSpan>,
{
    select! { Token::Identifier(name) => name }
        .labelled("identifier")
        .spanned()
        .map(|name: Spanned<&str>| (name.inner.to_owned(), name.span.into_range()))
}

fn expression<'src, I>() -> impl Parser<'src, I, Expr, ParseError<'src>>
where
    I: ValueInput<'src, Token = Token<'src>, Span = SimpleSpan> + 'src,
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

        let atom = integer
            .or(name().map(|(name, span)| Expr::Name { name, span }))
            .or(expr.delimited_by(just(Token::LeftParen), just(Token::RightParen)));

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

        let sum = product
            .clone()
            .then(add_or_subtract.then(product).repeated().collect::<Vec<_>>())
            .map(Expr::chain);

        // Compare complete arithmetic expressions and allow one comparison at this level.
        let comparison = choice((
            just(Token::GreaterThan).to(Operator::Gt),
            just(Token::LessThan).to(Operator::Lt),
            just(Token::EqualEqual).to(Operator::Eq),
        ));
        sum.clone()
            .then(
                comparison
                    .then(sum)
                    .repeated()
                    .at_most(1)
                    .collect::<Vec<_>>(),
            )
            .map(Expr::chain)
    })
}
