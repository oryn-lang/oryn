use std::{collections::HashMap, ops::Range};

use chumsky::span::SimpleSpan;
use oryn_machine::{
    Instruction, IntArithmetic, IntArithmeticOp, IntComparison, IntComparisonOp, IntOperand,
    NativeFunctions, NativeParameter, ValueKind,
};

use crate::{
    SyntaxError,
    ast::{Block, Expr, Operator, SpannedExpr, Statement},
};

#[derive(Clone, Copy)]
pub(super) struct Local {
    pub(super) slot: usize,
    pub(super) kind: ValueKind,
    pub(super) mutable: bool,
}

pub(super) struct FunctionSignature {
    pub(super) index: usize,
    pub(super) parameters: Vec<ValueKind>,
    pub(super) result: ValueKind,
}

pub(super) struct CompileContext<'a, 'host> {
    pub(super) functions: &'a HashMap<String, FunctionSignature>,
    pub(super) natives: Option<&'a NativeFunctions<'host>>,
    pub(super) return_kind: Option<ValueKind>,
}

pub(super) fn emit_block(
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
                locals.insert(
                    binding.name,
                    Local {
                        slot,
                        kind,
                        mutable: binding.mutable,
                    },
                );
                instructions.push(Instruction::BindLocal);
            }
            Statement::Assign { name, span, value } => {
                let local = resolve_local(&name, &span, locals)?;
                if !local.mutable {
                    return Err(SyntaxError {
                        span,
                        message: format!("cannot assign to immutable binding `{name}`"),
                    });
                }

                emit_expected(value, local.kind, locals, instructions, context)?;
                instructions.push(Instruction::StoreLocal(local.slot));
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
                let false_jump = emit_false_jump(condition, locals, instructions, context)?;

                emit_scoped_block(body, locals, instructions, context)?;

                if let Some(els) = els {
                    let end_jump = instructions.len();
                    instructions.push(Instruction::Jump(0));

                    patch_false_jump(instructions, false_jump);

                    emit_scoped_block(els, locals, instructions, context)?;
                    instructions[end_jump] = Instruction::Jump(instructions.len());
                } else {
                    patch_false_jump(instructions, false_jump);
                }
            }
            Statement::While { condition, body } => {
                let loop_start = instructions.len();
                let exit_jump = emit_false_jump(condition, locals, instructions, context)?;

                emit_scoped_block(body, locals, instructions, context)?;
                instructions.push(Instruction::Jump(loop_start));
                patch_false_jump(instructions, exit_jump);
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

fn emit_false_jump(
    condition: SpannedExpr,
    locals: &HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Result<usize, SyntaxError> {
    let jump = if let Some(comparison) = direct_comparison(&condition, locals)? {
        Instruction::JumpIfCompareFalse {
            comparison: Box::new(comparison),
            target: 0,
        }
    } else {
        emit_expected(condition, ValueKind::Bool, locals, instructions, context)?;
        Instruction::JumpIfFalse(0)
    };
    let index = instructions.len();
    instructions.push(jump);

    Ok(index)
}

fn patch_false_jump(instructions: &mut [Instruction], index: usize) {
    let destination = instructions.len();
    match &mut instructions[index] {
        Instruction::JumpIfFalse(target) | Instruction::JumpIfCompareFalse { target, .. } => {
            *target = destination;
        }
        _ => unreachable!("expected a conditional jump"),
    }
}

fn direct_comparison(
    condition: &SpannedExpr,
    locals: &HashMap<String, Local>,
) -> Result<Option<IntComparison>, SyntaxError> {
    let Expr::Chain { first, rest } = &condition.inner else {
        return Ok(None);
    };
    let [(operator, second)] = rest.as_slice() else {
        return Ok(None);
    };
    let op = match operator {
        Operator::Gt => IntComparisonOp::Gt,
        Operator::Ge => IntComparisonOp::Ge,
        Operator::Lt => IntComparisonOp::Lt,
        Operator::Le => IntComparisonOp::Le,
        Operator::Eq => IntComparisonOp::Eq,
        Operator::Ne => IntComparisonOp::Ne,
        _ => return Ok(None),
    };

    Ok(
        direct_int_operands(first, second, locals)?.map(|(left, right)| IntComparison {
            op,
            left,
            right,
        }),
    )
}

fn direct_arithmetic(
    first: &SpannedExpr,
    rest: &[(Operator, SpannedExpr)],
    locals: &HashMap<String, Local>,
) -> Result<Option<IntArithmetic>, SyntaxError> {
    let [(operator, second)] = rest else {
        return Ok(None);
    };
    let op = match operator {
        Operator::Add => IntArithmeticOp::Add,
        Operator::Sub => IntArithmeticOp::Sub,
        Operator::Mul => IntArithmeticOp::Mul,
        Operator::Div => IntArithmeticOp::Div,
        _ => return Ok(None),
    };

    Ok(
        direct_int_operands(first, second, locals)?.map(|(left, right)| IntArithmetic {
            op,
            left,
            right,
        }),
    )
}

fn direct_int_operands(
    first: &SpannedExpr,
    second: &SpannedExpr,
    locals: &HashMap<String, Local>,
) -> Result<Option<(IntOperand, IntOperand)>, SyntaxError> {
    let Some(left) = direct_int_operand(first, locals)? else {
        return Ok(None);
    };
    Ok(direct_int_operand(second, locals)?.map(|right| (left, right)))
}

fn direct_int_operand(
    expr: &SpannedExpr,
    locals: &HashMap<String, Local>,
) -> Result<Option<IntOperand>, SyntaxError> {
    let operand = match &expr.inner {
        Expr::Int(value) => IntOperand::Constant(*value),
        Expr::Name { name, span } => {
            let local = resolve_local(name, span, locals)?;
            expect_type(ValueKind::Int, local.kind, expr.span)?;
            IntOperand::Local(local.slot)
        }
        _ => return Ok(None),
    };

    Ok(Some(operand))
}

fn resolve_local(
    name: &str,
    span: &Range<usize>,
    locals: &HashMap<String, Local>,
) -> Result<Local, SyntaxError> {
    locals.get(name).copied().ok_or_else(|| SyntaxError {
        span: span.clone(),
        message: format!("undefined name `{name}`"),
    })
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
            let local = resolve_local(&name, &span, locals)?;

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
            if let Some(arithmetic) = direct_arithmetic(&first, &rest, locals)? {
                instructions.push(Instruction::IntArithmetic(Box::new(arithmetic)));
                return Ok(ValueKind::Int);
            }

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
