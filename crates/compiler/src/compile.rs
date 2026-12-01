use std::{collections::HashMap, ops::Range};

use chumsky::{
    input::{Stream, ValueInput},
    prelude::*,
};
use logos::Logos;
use oryn_machine::{Function, Instruction, NativeFunctions, NativeParameter, Program, ValueKind};

use crate::{error::SyntaxError, lexer::Token};

/// An expression parsed from Oryn source.
#[derive(Debug)]
pub enum Expr {
    Int(i64),
    String(String),
    Bool(bool),
    Not {
        count: usize,
        operand: Box<Spanned<Expr>>,
    },
    Name {
        name: String,
        span: Range<usize>,
    },
    Call {
        name: String,
        span: Range<usize>,
        arguments: Vec<Spanned<Expr>>,
    },
    Chain {
        first: Box<Spanned<Expr>>,
        rest: Vec<(Operator, Spanned<Expr>)>,
    },
}

impl Expr {
    fn chain((first, rest): (SpannedExpr, Vec<(Operator, SpannedExpr)>)) -> SpannedExpr {
        match rest.last() {
            None => first,
            Some((_, last)) => Spanned {
                span: (first.span.start..last.span.end).into(),
                inner: Self::Chain {
                    first: Box::new(first),
                    rest,
                },
            },
        }
    }
}

type SpannedExpr = Spanned<Expr>;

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
    initializer: SpannedExpr,
}

#[derive(Clone, Copy)]
struct Local {
    slot: usize,
    kind: ValueKind,
}

struct Parameter {
    name: String,
    span: Range<usize>,
    kind: ValueKind,
}

struct FunctionDecl {
    name: String,
    span: Range<usize>,
    parameters: Vec<Parameter>,
    result: ValueKind,
    body: Block,
}

struct FunctionSignature {
    index: usize,
    parameters: Vec<ValueKind>,
    result: ValueKind,
}

struct CompileContext<'a, 'host> {
    functions: &'a HashMap<String, FunctionSignature>,
    natives: Option<&'a NativeFunctions<'host>>,
    return_kind: Option<ValueKind>,
}

enum Statement {
    Bind(Binding),
    Function(FunctionDecl),
    Call {
        name: String,
        span: Range<usize>,
        arguments: Vec<SpannedExpr>,
    },
    If {
        condition: SpannedExpr,
        body: Block,
        els: Option<Block>,
    },
}

struct Block {
    statements: Vec<Statement>,
    result: Option<SpannedExpr>,
}

impl Block {
    fn always_returns(&self) -> bool {
        self.result.is_some()
            || self.statements.iter().any(|statement| {
                matches!(statement, Statement::If { body, els: Some(els), .. }
                    if body.always_returns() && els.always_returns())
            })
    }
}

type ParseError<'src> = extra::Err<Rich<'src, Token<'src>>>;

/// Compiles a source file into bytecode. Pass `None` to compile without native functions.
pub fn compile(
    source: &str,
    natives: Option<&NativeFunctions<'_>>,
) -> Result<Program, Vec<SyntaxError>> {
    let program = parse_program(source)?;
    emit_program(program, natives).map_err(|error| vec![error])
}

fn emit_program(
    program: Block,
    natives: Option<&NativeFunctions<'_>>,
) -> Result<Program, SyntaxError> {
    let mut signatures = HashMap::new();
    let mut declarations = Vec::new();
    let mut statements = Vec::new();
    for statement in program.statements {
        let Statement::Function(declaration) = statement else {
            statements.push(statement);
            continue;
        };
        if signatures.contains_key(&declaration.name)
            || natives
                .and_then(|natives| natives.parameters(&declaration.name))
                .is_some()
        {
            return Err(SyntaxError {
                span: declaration.span,
                message: format!("duplicate function `{}`", declaration.name),
            });
        }

        signatures.insert(
            declaration.name.clone(),
            FunctionSignature {
                index: declarations.len(),
                parameters: declaration
                    .parameters
                    .iter()
                    .map(|parameter| parameter.kind)
                    .collect(),
                result: declaration.result,
            },
        );
        declarations.push(declaration);
    }

    let context = CompileContext {
        functions: &signatures,
        natives,
        return_kind: None,
    };
    let returns = program.result.is_some();
    let mut entry = Vec::new();
    emit_block(
        Block {
            statements,
            result: program.result,
        },
        &mut HashMap::new(),
        &mut entry,
        &context,
    )?;
    if !returns {
        entry.push(Instruction::Halt);
    }

    let mut functions = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        let mut locals = HashMap::new();
        let signature = &signatures[&declaration.name];
        for (slot, parameter) in declaration.parameters.into_iter().enumerate() {
            if locals
                .insert(
                    parameter.name.clone(),
                    Local {
                        slot,
                        kind: parameter.kind,
                    },
                )
                .is_some()
            {
                return Err(SyntaxError {
                    span: parameter.span,
                    message: format!("duplicate parameter `{}`", parameter.name),
                });
            }
        }

        let returns = declaration.body.always_returns();
        let mut instructions = Vec::new();
        let context = CompileContext {
            return_kind: Some(signature.result),
            ..context
        };
        emit_block(declaration.body, &mut locals, &mut instructions, &context)?;
        if !returns {
            return Err(SyntaxError {
                span: declaration.span,
                message: format!(
                    "function `{}` can finish without returning a value",
                    declaration.name
                ),
            });
        }

        functions.push(Function {
            name: declaration.name,
            parameters: signature.parameters.clone(),
            result: signature.result,
            instructions,
        });
    }

    Ok(Program { entry, functions })
}

fn emit_block(
    block: Block,
    locals: &mut HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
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
                let kind = emit(binding.initializer, locals, instructions, context)?;
                let slot = locals.len();
                locals.insert(binding.name, Local { slot, kind });
                instructions.push(Instruction::BindLocal);
            }
            Statement::Function(declaration) => {
                return Err(SyntaxError {
                    span: declaration.span,
                    message: "function declarations must be at file scope".into(),
                });
            }
            Statement::Call {
                name,
                span,
                arguments,
            } => {
                if let Some(signature) = context.functions.get(&name) {
                    emit_user_call(
                        signature,
                        &name,
                        span,
                        arguments,
                        locals,
                        instructions,
                        context,
                    )?;
                    instructions.push(Instruction::Pop);
                    continue;
                }
                let Some(parameters) = context
                    .natives
                    .and_then(|natives| natives.parameters(&name))
                else {
                    return Err(SyntaxError {
                        span,
                        message: format!("unknown native function `{name}`"),
                    });
                };

                let argc = arguments.len();
                let expected = parameters.len();
                if argc != expected {
                    return Err(SyntaxError {
                        span,
                        message: format!(
                            "native function `{name}` expects {expected} arguments, found {argc}"
                        ),
                    });
                }

                for (argument, parameter) in arguments.into_iter().zip(parameters) {
                    match *parameter {
                        NativeParameter::Exact(expected) => {
                            emit_expected(argument, expected, locals, instructions, context)?;
                        }
                        NativeParameter::Any => {
                            emit(argument, locals, instructions, context)?;
                        }
                    }
                }

                instructions.push(Instruction::CallNative { name, argc });
            }
            Statement::If {
                condition,
                body,
                els,
            } => {
                emit_expected(condition, ValueKind::Bool, locals, instructions, context)?;

                let false_jump = instructions.len();
                instructions.push(Instruction::JumpIfFalse(0));

                emit_scoped_block(body, locals, instructions, context)?;

                if let Some(els) = els {
                    let end_jump = instructions.len();
                    instructions.push(Instruction::Jump(0));

                    instructions[false_jump] = Instruction::JumpIfFalse(instructions.len());

                    emit_scoped_block(els, locals, instructions, context)?;
                    instructions[end_jump] = Instruction::Jump(instructions.len());
                } else {
                    instructions[false_jump] = Instruction::JumpIfFalse(instructions.len());
                }
            }
        }
    }

    if let Some(result) = block.result {
        if let Some(expected) = context.return_kind {
            emit_expected(result, expected, locals, instructions, context)?;
        } else {
            emit(result, locals, instructions, context)?;
        }
        instructions.push(Instruction::Return);
    }

    Ok(())
}

fn emit(
    expr: SpannedExpr,
    locals: &HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Result<ValueKind, SyntaxError> {
    let kind = match expr.inner {
        Expr::Int(value) => {
            instructions.push(Instruction::PushInt(value));
            ValueKind::Int
        }
        Expr::String(value) => {
            instructions.push(Instruction::PushString(value));
            ValueKind::String
        }
        Expr::Bool(value) => {
            instructions.push(Instruction::PushBool(value));
            ValueKind::Bool
        }
        Expr::Not { count, operand } => {
            emit_expected(*operand, ValueKind::Bool, locals, instructions, context)?;

            for _ in 0..count {
                instructions.push(Instruction::NotBool);
            }
            ValueKind::Bool
        }
        Expr::Name { name, span } => {
            let local = locals.get(&name).ok_or_else(|| SyntaxError {
                span,
                message: format!("undefined name `{name}`"),
            })?;

            instructions.push(Instruction::LoadLocal(local.slot));
            local.kind
        }
        Expr::Call {
            name,
            span,
            arguments,
        } => {
            let signature = context.functions.get(&name).ok_or_else(|| SyntaxError {
                span: span.clone(),
                message: if context
                    .natives
                    .and_then(|natives| natives.parameters(&name))
                    .is_some()
                {
                    format!("native function `{name}` does not return a value")
                } else {
                    format!("unknown function `{name}`")
                },
            })?;
            emit_user_call(
                signature,
                &name,
                span,
                arguments,
                locals,
                instructions,
                context,
            )?;
            signature.result
        }
        Expr::Chain { first, rest } => {
            let mut left_span = first.span;
            let mut kind = emit(*first, locals, instructions, context)?;

            for (operator, operand) in rest {
                let operand_end = operand.span.end;
                let (instruction, result) = match operator {
                    Operator::Add => (Instruction::AddInt, ValueKind::Int),
                    Operator::Sub => (Instruction::SubInt, ValueKind::Int),
                    Operator::Mul => (Instruction::MulInt, ValueKind::Int),
                    Operator::Div => (Instruction::DivInt, ValueKind::Int),
                    Operator::Gt => (Instruction::IntGt, ValueKind::Bool),
                    Operator::Ge => (Instruction::IntGe, ValueKind::Bool),
                    Operator::Lt => (Instruction::IntLt, ValueKind::Bool),
                    Operator::Le => (Instruction::IntLe, ValueKind::Bool),
                    Operator::Eq => (Instruction::IntEq, ValueKind::Bool),
                    Operator::Ne => (Instruction::IntNe, ValueKind::Bool),
                    Operator::And | Operator::Or => {
                        expect_type(ValueKind::Bool, kind, left_span)?;
                        let when = matches!(operator, Operator::Or);
                        let jump = instructions.len();
                        instructions.push(Instruction::ShortCircuit { when, target: 0 });

                        emit_expected(operand, ValueKind::Bool, locals, instructions, context)?;
                        instructions.push(Instruction::CheckBool);
                        instructions[jump] = Instruction::ShortCircuit {
                            when,
                            target: instructions.len(),
                        };

                        kind = ValueKind::Bool;
                        left_span.end = operand_end;
                        continue;
                    }
                };

                expect_type(ValueKind::Int, kind, left_span)?;
                emit_expected(operand, ValueKind::Int, locals, instructions, context)?;
                instructions.push(instruction);
                kind = result;
                left_span.end = operand_end;
            }
            kind
        }
    };

    Ok(kind)
}

fn emit_user_call(
    signature: &FunctionSignature,
    name: &str,
    span: Range<usize>,
    arguments: Vec<SpannedExpr>,
    locals: &HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Result<(), SyntaxError> {
    let argc = arguments.len();
    let expected = signature.parameters.len();
    if argc != expected {
        return Err(SyntaxError {
            span,
            message: format!("function `{name}` expects {expected} arguments, found {argc}"),
        });
    }
    for (argument, expected) in arguments.into_iter().zip(&signature.parameters) {
        emit_expected(argument, *expected, locals, instructions, context)?;
    }

    instructions.push(Instruction::Call {
        function: signature.index,
        argc,
    });
    Ok(())
}

fn emit_expected(
    expr: SpannedExpr,
    expected: ValueKind,
    locals: &HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Result<(), SyntaxError> {
    let span = expr.span;
    let actual = emit(expr, locals, instructions, context)?;
    expect_type(expected, actual, span)
}

fn expect_type(
    expected: ValueKind,
    actual: ValueKind,
    span: SimpleSpan,
) -> Result<(), SyntaxError> {
    if actual != expected {
        return Err(SyntaxError {
            span: span.into_range(),
            message: format!("expected {expected}, found {actual}"),
        });
    }

    Ok(())
}

fn emit_scoped_block(
    block: Block,
    locals: &HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Result<(), SyntaxError> {
    let mut block_locals = locals.clone();
    let returns = block.result.is_some();

    emit_block(block, &mut block_locals, instructions, context)?;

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
        let call = name()
            .then(arguments(expr.clone()))
            .then_ignore(just(Token::Semicolon))
            .map(|((name, span), arguments)| Statement::Call {
                name,
                span,
                arguments,
            });

        let braced_block = block.delimited_by(just(Token::LeftBrace), just(Token::RightBrace));
        let parameter = name()
            .then_ignore(just(Token::Colon))
            .then(type_name())
            .map(|((name, span), kind)| Parameter { name, span, kind });
        let parameters = parameter
            .separated_by(just(Token::Comma))
            .collect()
            .delimited_by(just(Token::LeftParen), just(Token::RightParen));
        let function = name()
            .then(parameters)
            .then_ignore(just(Token::Arrow))
            .then(type_name())
            .then(braced_block.clone())
            .map(|((((name, span), parameters), result), body)| {
                Statement::Function(FunctionDecl {
                    name,
                    span,
                    parameters,
                    result,
                    body,
                })
            });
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
            .or(function)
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

fn type_name<'src, I>() -> impl Parser<'src, I, ValueKind, ParseError<'src>> + Clone
where
    I: ValueInput<'src, Token = Token<'src>, Span = SimpleSpan>,
{
    name().try_map(|(name, _), span| match name.as_str() {
        "Int" => Ok(ValueKind::Int),
        "Bool" => Ok(ValueKind::Bool),
        "Str" => Ok(ValueKind::String),
        _ => Err(Rich::custom(span, format!("unknown type `{name}`"))),
    })
}

fn arguments<'src, I>(
    expr: impl Parser<'src, I, SpannedExpr, ParseError<'src>> + Clone,
) -> impl Parser<'src, I, Vec<SpannedExpr>, ParseError<'src>> + Clone
where
    I: ValueInput<'src, Token = Token<'src>, Span = SimpleSpan>,
{
    expr.separated_by(just(Token::Comma))
        .collect()
        .delimited_by(just(Token::LeftParen), just(Token::RightParen))
}

fn expression<'src, I>() -> impl Parser<'src, I, SpannedExpr, ParseError<'src>> + Clone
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

        let call = name()
            .then(arguments(expr.clone()))
            .map(|((name, span), arguments)| Expr::Call {
                name,
                span,
                arguments,
            });
        let atom = integer
            .or(string)
            .or(boolean)
            .or(call)
            .or(name().map(|(name, span)| Expr::Name { name, span }))
            .or(expr
                .delimited_by(just(Token::LeftParen), just(Token::RightParen))
                .map(|expr: SpannedExpr| expr.inner))
            .spanned();

        let unary = just(Token::Bang)
            .repeated()
            .count()
            .then(atom)
            .spanned()
            .map(|prefix: Spanned<(usize, SpannedExpr)>| {
                let (count, operand) = prefix.inner;
                if count == 0 {
                    operand
                } else {
                    Spanned {
                        span: prefix.span,
                        inner: Expr::Not {
                            count,
                            operand: Box::new(operand),
                        },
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
