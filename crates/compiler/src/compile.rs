use std::{collections::HashMap, ops::Range};

use chumsky::{
    input::{Stream, ValueInput},
    prelude::*,
};
use logos::Logos;
use oryn_machine::{Instruction, NativeFunctions};

use crate::{error::SyntaxError, lexer::Token};

/// An expression parsed from Oryn source.
#[derive(Debug)]
pub enum Expr {
    Int(i64),
    String(String),
    Bool(bool),
    Not {
        count: usize,
        operand: Box<Expr>,
    },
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
    Ge,
    Lt,
    Le,
    Eq,
    Ne,
    And,
    Or,
}

struct Binding {
    name: String,
    span: Range<usize>,
    initializer: Expr,
}

enum Statement {
    Bind(Binding),
    Call {
        name: String,
        span: Range<usize>,
        arguments: Vec<Expr>,
    },
    If {
        condition: Expr,
        body: Block,
        els: Option<Block>,
    },
}

struct Block {
    statements: Vec<Statement>,
    result: Option<Expr>,
}

type ParseError<'src> = extra::Err<Rich<'src, Token<'src>>>;

/// Compiles a source file into bytecode. Pass `None` to compile without native functions.
pub fn compile(
    source: &str,
    natives: Option<&NativeFunctions<'_>>,
) -> Result<Vec<Instruction>, Vec<SyntaxError>> {
    let program = parse_program(source)?;
    let returns = program.result.is_some();
    let mut instructions = Vec::new();
    emit_block(program, &mut HashMap::new(), &mut instructions, natives)
        .map_err(|error| vec![error])?;

    if !returns {
        instructions.push(Instruction::Halt);
    }

    Ok(instructions)
}

fn emit_block(
    block: Block,
    locals: &mut HashMap<String, usize>,
    instructions: &mut Vec<Instruction>,
    natives: Option<&NativeFunctions<'_>>,
) -> Result<(), SyntaxError> {
    for statement in block.statements {
        match statement {
            Statement::Bind(binding) => {
                if locals.contains_key(&binding.name) {
                    return Err(SyntaxError {
                        span: binding.span,
                        message: format!("duplicate binding `{}`", binding.name),
                    });
                }

                // A binding enters scope after its initializer has been compiled.
                emit(binding.initializer, locals, instructions)?;
                locals.insert(binding.name, locals.len());
                instructions.push(Instruction::BindLocal);
            }
            Statement::Call {
                name,
                span,
                arguments,
            } => {
                let Some(expected) = natives.and_then(|natives| natives.arity(&name)) else {
                    return Err(SyntaxError {
                        span,
                        message: format!("unknown native function `{name}`"),
                    });
                };

                let argc = arguments.len();
                if argc != expected {
                    return Err(SyntaxError {
                        span,
                        message: format!(
                            "native function `{name}` expects {expected} arguments, found {argc}"
                        ),
                    });
                }

                for argument in arguments {
                    emit(argument, locals, instructions)?;
                }

                instructions.push(Instruction::CallNative { name, argc });
            }
            Statement::If {
                condition,
                body,
                els,
            } => {
                emit(condition, locals, instructions)?;

                let false_jump = instructions.len();
                instructions.push(Instruction::JumpIfFalse(0));

                emit_scoped_block(body, locals, instructions, natives)?;

                if let Some(els) = els {
                    let end_jump = instructions.len();
                    instructions.push(Instruction::Jump(0));

                    instructions[false_jump] = Instruction::JumpIfFalse(instructions.len());

                    emit_scoped_block(els, locals, instructions, natives)?;
                    instructions[end_jump] = Instruction::Jump(instructions.len());
                } else {
                    instructions[false_jump] = Instruction::JumpIfFalse(instructions.len());
                }
            }
        }
    }

    if let Some(result) = block.result {
        emit(result, locals, instructions)?;
        instructions.push(Instruction::Return);
    }

    Ok(())
}

fn emit(
    expr: Expr,
    locals: &HashMap<String, usize>,
    instructions: &mut Vec<Instruction>,
) -> Result<(), SyntaxError> {
    match expr {
        Expr::Int(value) => instructions.push(Instruction::PushInt(value)),
        Expr::String(value) => instructions.push(Instruction::PushString(value)),
        Expr::Bool(value) => instructions.push(Instruction::PushBool(value)),
        Expr::Not { count, operand } => {
            emit(*operand, locals, instructions)?;

            for _ in 0..count {
                instructions.push(Instruction::NotBool);
            }
        }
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
                let instruction = match operator {
                    Operator::Add => Instruction::AddInt,
                    Operator::Sub => Instruction::SubInt,
                    Operator::Mul => Instruction::MulInt,
                    Operator::Div => Instruction::DivInt,
                    Operator::Gt => Instruction::IntGt,
                    Operator::Ge => Instruction::IntGe,
                    Operator::Lt => Instruction::IntLt,
                    Operator::Le => Instruction::IntLe,
                    Operator::Eq => Instruction::IntEq,
                    Operator::Ne => Instruction::IntNe,
                    Operator::And | Operator::Or => {
                        let when = matches!(operator, Operator::Or);
                        let jump = instructions.len();
                        instructions.push(Instruction::ShortCircuit { when, target: 0 });

                        emit(operand, locals, instructions)?;
                        instructions.push(Instruction::CheckBool);
                        instructions[jump] = Instruction::ShortCircuit {
                            when,
                            target: instructions.len(),
                        };

                        continue;
                    }
                };

                emit(operand, locals, instructions)?;
                instructions.push(instruction);
            }
        }
    }

    Ok(())
}

fn emit_scoped_block(
    block: Block,
    locals: &HashMap<String, usize>,
    instructions: &mut Vec<Instruction>,
    natives: Option<&NativeFunctions<'_>>,
) -> Result<(), SyntaxError> {
    let mut block_locals = locals.clone();
    let returns = block.result.is_some();

    emit_block(block, &mut block_locals, instructions, natives)?;

    let new_locals = block_locals.len() - locals.len();
    if !returns && new_locals > 0 {
        instructions.push(Instruction::DropLocals(new_locals));
    }

    Ok(())
}

fn parse_program(source: &str) -> Result<Block, Vec<SyntaxError>> {
    let tokens = Token::lexer(source).spanned().map(|(token, span)| {
        let token = token.unwrap_or_else(|_| Token::Invalid(&source[span.clone()]));
        (token, SimpleSpan::from(span))
    });
    let end = SimpleSpan::from(source.len()..source.len());
    let input = Stream::from_iter(tokens).map(end, |(token, span)| (token, span));

    let program = block();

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

fn block<'src, I>() -> impl Parser<'src, I, Block, ParseError<'src>>
where
    I: ValueInput<'src, Token = Token<'src>, Span = SimpleSpan> + 'src,
{
    recursive(|block| {
        let expr = expression();
        let binding = name()
            .then_ignore(just(Token::Bind))
            .then(expr.clone())
            .then_ignore(just(Token::Semicolon))
            .map(|((name, span), initializer)| {
                Statement::Bind(Binding {
                    name,
                    span,
                    initializer,
                })
            });
        let arguments = expr
            .clone()
            .separated_by(just(Token::Comma))
            .collect()
            .delimited_by(just(Token::LeftParen), just(Token::RightParen));
        let call = name()
            .then(arguments)
            .then_ignore(just(Token::Semicolon))
            .map(|((name, span), arguments)| Statement::Call {
                name,
                span,
                arguments,
            });

        let braced_block = block.delimited_by(just(Token::LeftBrace), just(Token::RightBrace));
        let conditional = just(Token::If)
            .ignore_then(expr.clone())
            .then(braced_block.clone())
            .then(just(Token::Else).ignore_then(braced_block).or_not())
            .map(|((condition, body), els)| Statement::If {
                condition,
                body,
                els,
            });
        let return_statement = just(Token::Return)
            .ignore_then(expr)
            .then_ignore(just(Token::Semicolon));

        binding
            .or(call)
            .or(conditional)
            .repeated()
            .collect()
            .then(return_statement.or_not())
            .map(|(statements, result)| Block { statements, result })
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

fn expression<'src, I>() -> impl Parser<'src, I, Expr, ParseError<'src>> + Clone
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

        let boolean = select! {
            Token::True => Expr::Bool(true),
            Token::False => Expr::Bool(false),
        };

        let string =
            select! { Token::String(text) => Expr::String(text[1..text.len() - 1].to_owned()) }
                .labelled("string literal");

        let atom = integer
            .or(string)
            .or(boolean)
            .or(name().map(|(name, span)| Expr::Name { name, span }))
            .or(expr.delimited_by(just(Token::LeftParen), just(Token::RightParen)));

        let unary = just(Token::Bang)
            .repeated()
            .count()
            .then(atom)
            .map(|(count, operand)| {
                if count == 0 {
                    operand
                } else {
                    Expr::Not {
                        count,
                        operand: Box::new(operand),
                    }
                }
            });

        let multiply_or_divide = choice((
            just(Token::Star).to(Operator::Mul),
            just(Token::Slash).to(Operator::Div),
        ));
        let product = unary
            .clone()
            .then(
                multiply_or_divide
                    .then(unary)
                    .repeated()
                    .collect::<Vec<_>>(),
            )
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
        let compare = choice((
            just(Token::GreaterThan).to(Operator::Gt),
            just(Token::GreaterEqual).to(Operator::Ge),
            just(Token::LessThan).to(Operator::Lt),
            just(Token::LessEqual).to(Operator::Le),
            just(Token::EqualEqual).to(Operator::Eq),
            just(Token::NotEqual).to(Operator::Ne),
        ));
        let comparison = sum
            .clone()
            .then(compare.then(sum).repeated().at_most(1).collect::<Vec<_>>())
            .map(Expr::chain)
            .boxed();

        let and = just(Token::AndAnd).to(Operator::And);
        let conjunction = comparison
            .clone()
            .then(and.then(comparison).repeated().collect::<Vec<_>>())
            .map(Expr::chain);

        let or = just(Token::OrOr).to(Operator::Or);
        conjunction
            .clone()
            .then(or.then(conjunction).repeated().collect::<Vec<_>>())
            .map(Expr::chain)
    })
}
