use std::{cell::RefCell, collections::HashMap, ops::Range};

use chumsky::span::SimpleSpan;
use oryn_machine::{
    Instruction, IntArithmetic, IntArithmeticOp, IntComparison, IntComparisonOp, IntOperand,
    NativeFunctions, NativeParameter, StructLayout, Type,
};

use crate::{
    StructSymbols, SyntaxError,
    ast::{Block, Expr, Operator, SpannedExpr, Statement},
    traits::{MethodReceiver, Receiver, Traits},
    types::StructTypes,
};

#[derive(Clone, Copy)]
pub(super) struct Local {
    pub(super) slot: usize,
    pub(super) kind: Type,
    pub(super) mutable: bool,
}

pub(super) struct FunctionSignature {
    pub(super) index: usize,
    pub(super) parameters: Vec<Type>,
    pub(super) result: Type,
}

pub(super) struct CompileContext<'a, 'host> {
    pub(super) functions: &'a HashMap<String, FunctionSignature>,
    pub(super) structs: &'a StructTypes,
    pub(super) natives: Option<&'a NativeFunctions<'host>>,
    pub(super) return_kind: Option<Type>,
    pub(super) symbols: Option<&'a RefCell<StructSymbols>>,
    pub(super) traits: &'a Traits<'a>,
    pub(super) receiver: Option<Receiver<'a>>,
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
            Statement::Assign {
                name,
                span,
                fields,
                value,
            } => {
                let local = resolve_local(&name, &span, locals)?;
                let mut kind = local.kind;
                let mut path = Vec::with_capacity(fields.len());
                let mut through_handle = false;

                let mut fields = fields.into_iter();
                while let Some((mut field, mut span)) = fields.next() {
                    through_handle |= matches!(kind, Type::ManagedStruct(_));
                    if let Some(layout) = kind.struct_layout()
                        && context.traits.composition(layout, &field).is_some()
                    {
                        let (member, member_span) = fields.next().ok_or_else(|| SyntaxError {
                            span: span.clone(),
                            message: format!("composition `{field}` requires a field name"),
                        })?;
                        field = format!("{field}.{member}");
                        span = member_span;
                    }
                    let (slot, field_kind) = resolve_field(kind, &field, span, context)?;
                    path.push(slot);
                    kind = field_kind;
                }
                if !local.mutable && !through_handle {
                    return Err(SyntaxError {
                        span,
                        message: format!("cannot assign to immutable binding `{name}`"),
                    });
                }

                emit_expected(value, kind, locals, instructions, context)?;
                instructions.push(if path.is_empty() {
                    Instruction::StoreLocal(local.slot)
                } else {
                    Instruction::StoreLocalField {
                        local: local.slot,
                        path: path.into_boxed_slice(),
                    }
                });
            }
            Statement::Function(declaration) => {
                return Err(SyntaxError {
                    span: declaration.span,
                    message: "function declarations must be at file scope".into(),
                });
            }
            Statement::Struct(declaration) => {
                return Err(SyntaxError {
                    span: declaration.span,
                    message: "struct declarations must be at file scope".into(),
                });
            }
            Statement::Trait(declaration) => {
                return Err(SyntaxError {
                    span: declaration.span,
                    message: "trait declarations must be at file scope".into(),
                });
            }
            Statement::TraitImpl(implementation) => {
                return Err(SyntaxError {
                    span: implementation.target.span,
                    message: "trait implementations must be at file scope".into(),
                });
            }
            Statement::MethodCall(call) => {
                emit(call, locals, instructions, context)?;
                instructions.push(Instruction::Pop);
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
                    let span = argument.span;
                    let actual = emit(argument, locals, instructions, context)?;
                    if let NativeParameter::Exact(expected) = *parameter
                        && expected != actual.kind()
                    {
                        return Err(SyntaxError {
                            span: span.into_range(),
                            message: format!(
                                "expected {expected}, found {}",
                                context.structs.name(actual)
                            ),
                        });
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
    let jump = if let Some(comparison) = direct_comparison(&condition, locals, context.structs)? {
        Instruction::JumpIfCompareFalse {
            comparison: Box::new(comparison),
            target: 0,
        }
    } else {
        emit_expected(condition, Type::Bool, locals, instructions, context)?;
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
    structs: &StructTypes,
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
        direct_int_operands(first, second, locals, structs)?.map(|(left, right)| IntComparison {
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
    structs: &StructTypes,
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
        direct_int_operands(first, second, locals, structs)?.map(|(left, right)| IntArithmetic {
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
    structs: &StructTypes,
) -> Result<Option<(IntOperand, IntOperand)>, SyntaxError> {
    let Some(left) = direct_int_operand(first, locals, structs)? else {
        return Ok(None);
    };
    Ok(direct_int_operand(second, locals, structs)?.map(|right| (left, right)))
}

fn direct_int_operand(
    expr: &SpannedExpr,
    locals: &HashMap<String, Local>,
    structs: &StructTypes,
) -> Result<Option<IntOperand>, SyntaxError> {
    let operand = match &expr.inner {
        Expr::Int(value) => IntOperand::Constant(*value),
        Expr::Name { name, span } => {
            let local = resolve_local(name, span, locals)?;
            expect_type(Type::Int, local.kind, expr.span, structs)?;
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
) -> Result<Type, SyntaxError> {
    let kind = match expr.inner {
        Expr::Int(value) => {
            instructions.push(Instruction::PushInt(value));
            Type::Int
        }
        Expr::String(value) => {
            instructions.push(Instruction::PushString(value));
            Type::String
        }
        Expr::Bool(value) => {
            instructions.push(Instruction::PushBool(value));
            Type::Bool
        }
        Expr::Not { count, operand } => {
            emit_expected(*operand, Type::Bool, locals, instructions, context)?;

            for _ in 0..count {
                instructions.push(Instruction::NotBool);
            }
            Type::Bool
        }
        Expr::Name { name, span } => {
            let local = resolve_local(&name, &span, locals)?;

            instructions.push(Instruction::LoadLocal(local.slot));
            local.kind
        }
        Expr::Struct {
            name,
            span,
            fields,
            managed,
        } => {
            let index = context.structs.index(&name).ok_or_else(|| SyntaxError {
                span: span.clone(),
                message: format!("unknown struct `{name}`"),
            })?;
            let layout = &context.structs.layouts[index];
            if let Some(symbols) = context.symbols {
                symbols.borrow_mut().record(span.clone(), index, None);
            }
            let mut field_order = vec![usize::MAX; layout.fields.len()];

            for (offset, (field, span, value)) in fields.into_iter().enumerate() {
                let slot = field_slot(layout, &field, &span)?;
                if field_order[slot] != usize::MAX {
                    return Err(SyntaxError {
                        span,
                        message: format!("duplicate field `{field}`"),
                    });
                }
                if let Some(symbols) = context.symbols {
                    symbols.borrow_mut().record(span, index, Some(slot));
                }
                field_order[slot] = offset;
                emit_expected(
                    value,
                    layout.fields[slot].kind,
                    locals,
                    instructions,
                    context,
                )?;
            }

            if let Some(slot) = field_order.iter().position(|offset| *offset == usize::MAX) {
                let field = &layout.fields[slot].name;
                return Err(SyntaxError {
                    span,
                    message: format!("missing field `{field}` in `{name}`"),
                });
            }

            let field_order = field_order.into_boxed_slice();
            if managed {
                instructions.push(Instruction::MakeManagedStruct {
                    layout: index,
                    field_order,
                });
                Type::ManagedStruct(index)
            } else {
                instructions.push(Instruction::MakeStruct {
                    layout: index,
                    field_order,
                });
                Type::Struct(index)
            }
        }
        Expr::Field { .. } => {
            let span = expr.span.into_range();
            let base = emit_member_base(expr, false, locals, instructions, context)?;
            if let Some(alias) = base.alias {
                return Err(SyntaxError {
                    span,
                    message: format!("composition `{alias}` requires a field or method name"),
                });
            }

            base.kind
        }
        Expr::Receiver => {
            let Some(receiver) = context.receiver else {
                return Err(SyntaxError {
                    span: expr.span.into_range(),
                    message: "receiver is only available inside an instance method".into(),
                });
            };
            let Some(layout) = receiver.layout else {
                return Err(SyntaxError {
                    span: expr.span.into_range(),
                    message: "trait defaults can only access fields and methods of their trait"
                        .into(),
                });
            };

            instructions.push(Instruction::LoadLocal(0));
            Type::Struct(layout)
        }
        Expr::MethodCall {
            base,
            name,
            span,
            arguments,
        } => {
            let receiver = if matches!(base.inner, Expr::Receiver) {
                let receiver = context.receiver.ok_or_else(|| SyntaxError {
                    span: base.span.into_range(),
                    message: "receiver is only available inside an instance method".into(),
                })?;
                if receiver.layout.is_some() {
                    instructions.push(Instruction::LoadLocal(0));
                }
                MethodReceiver::WithinTrait(receiver)
            } else {
                let base = emit_member_base(*base, true, locals, instructions, context)?;
                let Type::Struct(layout) = base.kind else {
                    return Err(SyntaxError {
                        span,
                        message: format!(
                            "cannot call method `{name}` on {}",
                            context.structs.name(base.kind)
                        ),
                    });
                };
                match base.alias {
                    Some(alias) => MethodReceiver::Qualified {
                        layout,
                        interface: context
                            .traits
                            .composition(layout, &alias)
                            .expect("resolved composition"),
                        has_receiver: !base.is_static,
                    },
                    None if base.is_static => MethodReceiver::Static(layout),
                    None => MethodReceiver::Instance(layout),
                }
            };
            let (signature, target) =
                context
                    .traits
                    .resolve(receiver, &name, span.clone(), context.structs)?;
            let argc = emit_call_arguments(
                &signature.parameters,
                &name,
                span,
                arguments,
                locals,
                instructions,
                context,
            )?;
            if let Some(function) = target {
                instructions.push(Instruction::Call {
                    function,
                    argc: argc + usize::from(signature.has_receiver),
                });
            }

            signature.result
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
            if let Some(arithmetic) = direct_arithmetic(&first, &rest, locals, context.structs)? {
                instructions.push(Instruction::IntArithmetic(Box::new(arithmetic)));
                return Ok(Type::Int);
            }

            let mut left_span = first.span;
            let mut kind = emit(*first, locals, instructions, context)?;

            for (operator, operand) in rest {
                let operand_end = operand.span.end;
                let (instruction, result) = match operator {
                    Operator::Add => (Instruction::AddInt, Type::Int),
                    Operator::Sub => (Instruction::SubInt, Type::Int),
                    Operator::Mul => (Instruction::MulInt, Type::Int),
                    Operator::Div => (Instruction::DivInt, Type::Int),
                    Operator::Gt => (Instruction::IntGt, Type::Bool),
                    Operator::Ge => (Instruction::IntGe, Type::Bool),
                    Operator::Lt => (Instruction::IntLt, Type::Bool),
                    Operator::Le => (Instruction::IntLe, Type::Bool),
                    Operator::Eq => (Instruction::IntEq, Type::Bool),
                    Operator::Ne => (Instruction::IntNe, Type::Bool),
                    Operator::And | Operator::Or => {
                        expect_type(Type::Bool, kind, left_span, context.structs)?;
                        let when = matches!(operator, Operator::Or);
                        let jump = instructions.len();
                        instructions.push(Instruction::ShortCircuit { when, target: 0 });

                        emit_expected(operand, Type::Bool, locals, instructions, context)?;
                        instructions.push(Instruction::CheckBool);
                        instructions[jump] = Instruction::ShortCircuit {
                            when,
                            target: instructions.len(),
                        };

                        kind = Type::Bool;
                        left_span.end = operand_end;
                        continue;
                    }
                };

                expect_type(Type::Int, kind, left_span, context.structs)?;
                emit_expected(operand, Type::Int, locals, instructions, context)?;
                instructions.push(instruction);
                kind = result;
                left_span.end = operand_end;
            }
            kind
        }
    };

    Ok(kind)
}

struct MemberBase {
    kind: Type,
    alias: Option<String>,
    is_static: bool,
}

fn emit_member_base(
    expression: SpannedExpr,
    allow_static: bool,
    locals: &HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Result<MemberBase, SyntaxError> {
    if let Expr::Field { base, name, span } = expression.inner {
        if matches!(base.inner, Expr::Receiver)
            && let Some(receiver) = context.receiver
            && let Some(kind) =
                emit_composed_receiver_field(receiver, &name, &span, instructions, context)
        {
            return Ok(MemberBase {
                kind,
                alias: None,
                is_static: false,
            });
        }
        let mut base = emit_member_base(*base, allow_static, locals, instructions, context)?;
        if base.alias.is_none()
            && let Some(layout) = base.kind.struct_layout()
            && context.traits.composition(layout, &name).is_some()
        {
            base.alias = Some(name);
            return Ok(base);
        }
        if base.is_static {
            return Err(SyntaxError {
                span,
                message: format!(
                    "unknown composition `{name}` on `{}`",
                    context.structs.name(base.kind)
                ),
            });
        }
        let name = match base.alias.take() {
            Some(alias) => format!("{alias}.{name}"),
            None => name,
        };
        let (slot, kind) = resolve_field(base.kind, &name, span, context)?;
        instructions.push(Instruction::LoadField(slot));
        base.kind = kind;

        return Ok(base);
    }
    if allow_static
        && let Expr::Name { name, span } = &expression.inner
        && !locals.contains_key(name)
        && let Some(layout) = context.structs.index(name)
    {
        if let Some(symbols) = context.symbols {
            symbols.borrow_mut().record(span.clone(), layout, None);
        }
        return Ok(MemberBase {
            kind: Type::Struct(layout),
            alias: None,
            is_static: true,
        });
    }
    let kind = emit(expression, locals, instructions, context)?;

    Ok(MemberBase {
        kind,
        alias: None,
        is_static: false,
    })
}

fn emit_composed_receiver_field(
    receiver: Receiver<'_>,
    name: &str,
    span: &Range<usize>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Option<Type> {
    let (kind, slot) = context.traits.receiver_field(receiver, name)?;
    if let Some(slot) = slot {
        instructions.push(Instruction::LoadLocal(0));
        instructions.push(Instruction::LoadField(slot));
        if let Some(symbols) = context.symbols {
            symbols
                .borrow_mut()
                .record(span.clone(), receiver.layout.unwrap(), Some(slot));
        }
    }

    Some(kind)
}

fn resolve_field(
    kind: Type,
    name: &str,
    span: Range<usize>,
    context: &CompileContext<'_, '_>,
) -> Result<(usize, Type), SyntaxError> {
    let Some(index) = kind.struct_layout() else {
        return Err(SyntaxError {
            span,
            message: format!(
                "cannot access field `{name}` of {}",
                context.structs.name(kind)
            ),
        });
    };
    let layout = &context.structs.layouts[index];
    let slot = field_slot(layout, name, &span)?;
    if let Some(symbols) = context.symbols {
        symbols.borrow_mut().record(span, index, Some(slot));
    }

    Ok((slot, layout.fields[slot].kind))
}

fn field_slot(
    layout: &StructLayout,
    name: &str,
    span: &Range<usize>,
) -> Result<usize, SyntaxError> {
    layout
        .fields
        .iter()
        .position(|field| field.name == name)
        .ok_or_else(|| SyntaxError {
            span: span.clone(),
            message: format!("unknown field `{name}` on `{}`", layout.name),
        })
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
    let argc = emit_call_arguments(
        &signature.parameters,
        name,
        span,
        arguments,
        locals,
        instructions,
        context,
    )?;
    instructions.push(Instruction::Call {
        function: signature.index,
        argc,
    });
    Ok(())
}

fn emit_call_arguments(
    parameters: &[Type],
    name: &str,
    span: Range<usize>,
    arguments: Vec<SpannedExpr>,
    locals: &HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Result<usize, SyntaxError> {
    let argc = arguments.len();
    let expected = parameters.len();
    if argc != expected {
        return Err(SyntaxError {
            span,
            message: format!("function `{name}` expects {expected} arguments, found {argc}"),
        });
    }
    for (argument, expected) in arguments.into_iter().zip(parameters) {
        emit_expected(argument, *expected, locals, instructions, context)?;
    }

    Ok(argc)
}

fn emit_expected(
    expr: SpannedExpr,
    expected: Type,
    locals: &HashMap<String, Local>,
    instructions: &mut Vec<Instruction>,
    context: &CompileContext<'_, '_>,
) -> Result<(), SyntaxError> {
    let span = expr.span;
    let actual = emit(expr, locals, instructions, context)?;
    expect_type(expected, actual, span, context.structs)
}

fn expect_type(
    expected: Type,
    actual: Type,
    span: SimpleSpan,
    structs: &StructTypes,
) -> Result<(), SyntaxError> {
    if actual != expected {
        return Err(SyntaxError {
            span: span.into_range(),
            message: format!(
                "expected {}, found {}",
                structs.name(expected),
                structs.name(actual)
            ),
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
