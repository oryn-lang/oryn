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
                        mutable: false,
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

#[cfg(test)]
mod tests {
    use super::*;
    use oryn_machine::{
        IntArithmetic, IntArithmeticOp, IntComparison, IntComparisonOp, IntOperand, Machine, Value,
    };

    #[test]
    fn emits_direct_integer_arithmetic_in_source_operand_order() {
        let program = compile("n := 3; <- 20 - n;", None).unwrap();

        assert!(matches!(
            program.entry.as_slice(),
            [
                Instruction::PushInt(3),
                Instruction::BindLocal,
                Instruction::IntArithmetic(arithmetic),
                Instruction::Return,
            ] if matches!(
                arithmetic.as_ref(),
                IntArithmetic {
                    op: IntArithmeticOp::Sub,
                    left: IntOperand::Constant(20),
                    right: IntOperand::Local(0),
                }
            )
        ));
        assert!(matches!(
            Machine::new(program).execute(),
            Ok(Some(Value::Int(17)))
        ));
    }

    #[test]
    fn fuses_branch_comparisons_and_preserves_comparison_values() {
        let source = "f(n: Int) -> Bool { if n <= 1 { <- n <= 1; } <- false; } <- f(1);";
        let program = compile(source, None).unwrap();
        let instructions = &program.functions[0].instructions;

        assert!(matches!(
            &instructions[0],
            Instruction::JumpIfCompareFalse { comparison, target: 5 }
                if matches!(
                    comparison.as_ref(),
                    IntComparison {
                        op: IntComparisonOp::Le,
                        left: IntOperand::Local(0),
                        right: IntOperand::Constant(1),
                    }
                )
        ));
        assert!(matches!(
            &instructions[1..5],
            [
                Instruction::LoadLocal(0),
                Instruction::PushInt(1),
                Instruction::IntLe,
                Instruction::Return
            ]
        ));
        assert!(matches!(
            Machine::new(program).execute(),
            Ok(Some(Value::Bool(true)))
        ));
    }

    #[test]
    fn compiles_a_typed_forward_call() {
        let program = compile(
            "answer := double(21); double(n: Int) -> Int { <- n * 2; } <- answer;",
            None,
        )
        .unwrap_or_else(|errors| panic!("{errors:?}"));

        assert!(matches!(
            program.entry.as_slice(),
            [
                Instruction::PushInt(21),
                Instruction::Call {
                    function: 0,
                    argc: 1
                },
                Instruction::BindLocal,
                Instruction::LoadLocal(0),
                Instruction::Return,
            ]
        ));
        assert_eq!(program.functions.len(), 1);
    }

    #[test]
    fn rejects_invalid_function_arguments_and_returns() {
        let cases = [
            (
                "f(n: Int) -> Int { <- n; } <- f(false);",
                "false",
                "expected integer, found boolean",
            ),
            (
                "f() -> Int { <- \"text\"; }",
                "\"text\"",
                "expected integer, found string",
            ),
            (
                "f(n: Int) -> Int { if n > 0 { <- n; } }",
                "f",
                "function `f` can finish without returning a value",
            ),
        ];

        for (source, span, message) in cases {
            let errors = compile(source, None).unwrap_err();
            assert_eq!(errors[0].message(), message, "{source}");
            assert_eq!(&source[errors[0].span()], span, "{source}");
        }
    }

    #[test]
    fn rejects_assignments_to_immutable_bindings_and_values_of_the_wrong_type() {
        for (source, span, message) in [
            (
                "x := 1; x = 2;",
                "x",
                "cannot assign to immutable binding `x`",
            ),
            (
                "x :~ 1; x = false;",
                "false",
                "expected integer, found boolean",
            ),
            (
                "f(n: Int) -> Int { n = 2; <- n; }",
                "n",
                "cannot assign to immutable binding `n`",
            ),
        ] {
            let errors = compile(source, None).unwrap_err();

            assert_eq!(errors[0].message(), message, "{source}");
            assert_eq!(&source[errors[0].span()], span, "{source}");
        }
    }

    #[test]
    fn language_conformance() {
        let cases = [
            (
                "while",
                include_str!("../../../tests/conformance/while.on"),
                "",
                Some(5050),
            ),
            (
                "mutable-bindings",
                include_str!("../../../tests/conformance/mutable-bindings.on"),
                "40\n",
                Some(40),
            ),
            (
                "short-circuit",
                include_str!("../../../tests/conformance/short-circuit.on"),
                "false\ntrue\ntrue\ntrue\n",
                None,
            ),
            (
                "block-scope",
                include_str!("../../../tests/conformance/block-scope.on"),
                "7\n42\n",
                Some(99),
            ),
            (
                "recursion",
                include_str!("../../../tests/conformance/recursion.on"),
                "5\n",
                None,
            ),
        ];

        for (name, source, expected_output, expected_return) in cases {
            let mut natives = NativeFunctions::with_defaults();
            let program = compile(source, Some(&natives))
                .unwrap_or_else(|errors| panic!("{name}: {errors:?}"));
            let mut output = Vec::new();
            let result = Machine::new(program)
                .execute_with(&mut natives, &mut output)
                .unwrap_or_else(|error| panic!("{name}: {error}"));

            assert_eq!(output, expected_output.as_bytes(), "{name} output");
            let returned = result.map(|value| match value {
                Value::Int(value) => value,
                actual => panic!("{name}: unexpected return value {actual:?}"),
            });
            assert_eq!(returned, expected_return, "{name} return value");
        }
    }
}
