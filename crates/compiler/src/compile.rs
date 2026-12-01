use std::collections::HashMap;

use oryn_machine::{Function, Instruction, NativeFunctions, Program};

use crate::{
    SyntaxError,
    ast::{Block, Statement},
    emit::{CompileContext, FunctionSignature, Local, emit_block},
    parser::parse_program,
};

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

impl Block {
    fn always_returns(&self) -> bool {
        self.result.is_some()
            || self.statements.iter().any(|statement| {
                matches!(statement, Statement::If { body, els: Some(els), .. }
                    if body.always_returns() && els.always_returns())
            })
    }
}
