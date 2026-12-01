use std::{cell::RefCell, collections::HashMap};

use oryn_machine::{Function, Instruction, NativeFunctions, Program, Type};

use crate::{
    StructSymbols, SyntaxError,
    ast::{Block, Parameter, Statement},
    emit::{CompileContext, FunctionSignature, Local, emit_block},
    parser::parse_program,
    traits::{Receiver, Traits},
    types::StructTypes,
};

/// Compiles a source file into bytecode. Pass `None` to compile without native functions.
pub fn compile(
    source: &str,
    natives: Option<&NativeFunctions<'_>>,
) -> Result<Program, Vec<SyntaxError>> {
    let program = parse_program(source)?;
    emit_program(program, natives, None).map_err(|error| vec![error])
}

/// Resolves struct symbols, retaining those found before a semantic error.
pub fn struct_symbols(source: &str, natives: Option<&NativeFunctions<'_>>) -> StructSymbols {
    let symbols = RefCell::new(StructSymbols::default());

    if let Ok(program) = parse_program(source) {
        let _ = emit_program(program, natives, Some(&symbols));
    }

    symbols.into_inner()
}

fn emit_program(
    program: Block,
    natives: Option<&NativeFunctions<'_>>,
    symbols: Option<&RefCell<StructSymbols>>,
) -> Result<Program, SyntaxError> {
    let mut signatures = HashMap::new();
    let mut struct_declarations = Vec::new();
    let mut remaining = Vec::new();
    for statement in program.statements {
        match statement {
            Statement::Struct(declaration) => struct_declarations.push(declaration),
            _ => remaining.push(statement),
        }
    }
    if let Some(symbols) = symbols {
        symbols
            .borrow_mut()
            .collect(&struct_declarations, &remaining);
    }
    let mut structs = StructTypes::collect(struct_declarations)?;

    let mut declarations = Vec::new();
    let mut statements = Vec::new();
    let mut trait_declarations = Vec::new();
    let mut trait_implementations = Vec::new();
    for statement in remaining {
        let declaration = match statement {
            Statement::Function(declaration) => declaration,
            Statement::Trait(declaration) => {
                trait_declarations.push(declaration);
                continue;
            }
            Statement::TraitImpl(implementation) => {
                trait_implementations.push(implementation);
                continue;
            }
            _ => {
                statements.push(statement);
                continue;
            }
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
                    .map(|parameter| structs.resolve(&parameter.kind))
                    .collect::<Result<_, _>>()?,
                result: structs.resolve(&declaration.result)?,
            },
        );
        declarations.push(declaration);
    }

    let traits = Traits::collect(
        &trait_declarations,
        &trait_implementations,
        &mut structs,
        declarations.len(),
        symbols,
    )?;
    let context = CompileContext {
        functions: &signatures,
        structs: &structs,
        natives,
        return_kind: None,
        symbols,
        traits: &traits,
        receiver: None,
    };

    // Check defaults against the contract even when every implementation overrides them.
    for declaration in &trait_declarations {
        for method in &declaration.methods {
            let Some(body) = &method.body else {
                continue;
            };
            let signature = traits.signature(&declaration.name, &method.name);
            let context = CompileContext {
                return_kind: Some(signature.result),
                receiver: signature.has_receiver.then_some(Receiver {
                    interface: &declaration.name,
                    layout: None,
                }),
                ..context
            };
            emit_function_body(
                &method.name,
                &method.span,
                &method.parameters,
                &signature.parameters,
                body.clone(),
                &context,
            )?;
        }
    }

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
        let signature = &signatures[&declaration.name];
        let context = CompileContext {
            return_kind: Some(signature.result),
            ..context
        };
        let instructions = emit_function_body(
            &declaration.name,
            &declaration.span,
            &declaration.parameters,
            &signature.parameters,
            declaration.body,
            &context,
        )?;
        functions.push(Function {
            name: declaration.name,
            parameters: signature.parameters.clone(),
            result: signature.result,
            instructions,
        });
    }

    for method in traits.methods() {
        let name = format!(
            "{} + {}.{}",
            structs.layouts[method.layout].name, method.interface, method.declaration.name,
        );
        let context = CompileContext {
            return_kind: Some(method.signature.result),
            receiver: method.signature.has_receiver.then_some(Receiver {
                interface: method.interface,
                layout: Some(method.layout),
            }),
            ..context
        };
        let instructions = emit_function_body(
            &name,
            &method.declaration.span,
            &method.declaration.parameters,
            &method.signature.parameters,
            method.body.clone(),
            &context,
        )?;
        let mut parameters = method.signature.parameters.clone();
        if method.signature.has_receiver {
            parameters.insert(0, Type::Struct(method.layout));
        }
        functions.push(Function {
            name,
            parameters,
            result: method.signature.result,
            instructions,
        });
    }

    Ok(Program {
        entry,
        functions,
        structs: structs.layouts,
    })
}

fn emit_function_body(
    name: &str,
    span: &std::ops::Range<usize>,
    parameters: &[Parameter],
    kinds: &[Type],
    body: Block,
    context: &CompileContext<'_, '_>,
) -> Result<Vec<Instruction>, SyntaxError> {
    let mut locals = HashMap::new();

    if let Some(layout) = context.receiver.and_then(|receiver| receiver.layout) {
        locals.insert(
            ".".into(),
            Local {
                slot: 0,
                kind: Type::Struct(layout),
                mutable: false,
            },
        );
    }

    for (parameter, &kind) in parameters.iter().zip(kinds) {
        let slot = locals.len();
        if locals
            .insert(
                parameter.name.clone(),
                Local {
                    slot,
                    kind,
                    mutable: false,
                },
            )
            .is_some()
        {
            return Err(SyntaxError {
                span: parameter.span.clone(),
                message: format!("duplicate parameter `{}`", parameter.name),
            });
        }
    }

    let returns = body.always_returns();
    let mut instructions = Vec::new();
    emit_block(body, &mut locals, &mut instructions, context)?;
    if !returns {
        return Err(SyntaxError {
            span: span.clone(),
            message: format!("function `{name}` can finish without returning a value"),
        });
    }

    Ok(instructions)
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
    fn rejects_wrong_struct_types_and_invalid_fields() {
        let cases = [
            (
                "A :: { n: Int } B :: { n: Int } read(a: A) -> Int { <- a.n; } <- read(B { n: 1 });",
                "expected A, found B",
            ),
            (
                "A :: { n: Int } a := A { n: true };",
                "expected integer, found boolean",
            ),
            (
                "A :: { n: Int } a := A { n: 1, n: 2 };",
                "duplicate field `n`",
            ),
            (
                "A :: { n: Int, b: Bool } a := A { n: 1 };",
                "missing field `b` in `A`",
            ),
            (
                "A :: { n: Int } <- A { n: 1 }.missing;",
                "unknown field `missing` on `A`",
            ),
            (
                "A :: { n: Int } a := A { n: 1 }; a.n = 2;",
                "cannot assign to immutable binding `a`",
            ),
            (
                "A :: { n: Int } a :~ A { n: 1 }; a.n = false;",
                "expected integer, found boolean",
            ),
            (
                "A :: { n: Int } a :~ A { n: 1 }; a.missing = 2;",
                "unknown field `missing` on `A`",
            ),
        ];

        for (source, expected) in cases {
            let errors = compile(source, None).unwrap_err();
            assert_eq!(errors[0].message(), expected, "{source}");
        }
    }

    #[test]
    fn checks_trait_contracts_and_rejects_ambiguous_calls() {
        let cases = [
            (
                "T :: [ f(.) -> Int; ] A :: { n: Int } A + T []",
                "missing required method `f` of trait `T`",
            ),
            (
                "T :: [ f(.) -> Int; ] A :: { n: Int } A + T [ f(.) -> Bool { <- true; } ]",
                "signature of `f` does not match trait `T`",
            ),
            (
                "T :: [ f() -> Int; ] A :: { n: Int } A + T [ f(.) -> Int { <- .n; } ]",
                "signature of `f` does not match trait `T`",
            ),
            (
                "T :: [ f() -> Int { <- .n; } ]",
                "receiver is only available inside an instance method",
            ),
            (
                "T :: [ f() -> Int { <- 1; } ] A :: { n: Int } A + T [] a := A { n: 0 }; <- a.f();",
                "type `A` has no instance method `f`",
            ),
            (
                "T :: [ f(.) -> Int { <- 1; } ] A :: { n: Int } A + T [] <- A.f();",
                "type `A` has no static method `f`",
            ),
            (
                "T :: [ f(.) -> Int { <- .missing(); } ]",
                "trait `T` has no method `missing`",
            ),
            (
                "T :: [ f(.) -> Int { <- .n; } ]",
                "trait defaults can only access fields and methods of their trait",
            ),
            (
                "A :: { n: Int } T :: [] A + T [] A + T []",
                "duplicate implementation of `T` for `A`",
            ),
            (
                "A :: { n: Int } T :: [ armor: Int; ] U :: [ armor: Int; ] A + T [] A + U []",
                "composed field `armor` conflicts on `A`",
            ),
            (
                "A :: { machine: Int } T :: [] A + machine: T []",
                "composition name `machine` conflicts on `A`",
            ),
            (
                "A :: { n: Int } T :: [ armor: Int; ] A + machine: T [] <- A { n: 1 };",
                "missing field `machine.armor` in `A`",
            ),
            (
                "T :: [ f(.) -> Int { <- 1; } ] U :: [ f(.) -> Int { <- 2; } ]
                 A :: { n: Int } A + T [] A + U [] a := A { n: 0 }; <- a.f();",
                "ambiguous method `f` on `A`",
            ),
        ];

        for (source, expected) in cases {
            let errors = compile(source, None).unwrap_err();
            assert_eq!(errors[0].message(), expected, "{source}");
        }
    }

    #[test]
    fn default_methods_dispatch_within_their_trait_and_honor_overrides() {
        let source = "
            A :: { n: Int }
            a := A { n: 40 };
            result := a.total(1);

            T :: [
                value(.) -> Int { <- 0; }
                total(., extra: Int) -> Int { <- .value() + extra; }
            ]
            U :: [ value(.) -> Int { <- 1; } ]
            A + T [ value(.) -> Int { <- .n + 1; } ]
            A + U []
            <- result;
        ";
        let program = compile(source, None).unwrap();

        assert!(matches!(
            Machine::new(program).execute().unwrap(),
            Some(Value::Int(42))
        ));
    }

    #[test]
    fn static_methods_pass_only_explicit_arguments() {
        let source = "
            A :: { n: Int }
            T :: [ f(n: Int) -> Int; ]
            U :: [ f(.) -> Int; ]
            A + T [ f(n: Int) -> Int { <- n + 2; } ]
            A + U [ f(.) -> Int { <- .n; } ]
            <- A.f(39) + A { n: 1 }.f();
        ";
        let program = compile(source, None).unwrap();

        assert!(matches!(
            Machine::new(program).execute().unwrap(),
            Some(Value::Int(42))
        ));
    }

    #[test]
    fn named_compositions_support_static_calls_and_nested_value_fields() {
        let source = "
            Armor :: { rating: Int }
            Monster :: { hp: Int }
            Machine :: [ armor: Armor; rating() -> Int { <- 42; } ]
            Monster + machine: Machine []
            beast :~ Monster { hp: 100, machine.armor: Armor { rating: 0 } };
            beast.machine.armor.rating = Monster.machine.rating();
            <- beast.machine.armor.rating;
        ";
        let program = compile(source, None).unwrap();

        assert!(matches!(
            Machine::new(program).execute().unwrap(),
            Some(Value::Int(42))
        ));
    }

    #[test]
    fn distinguishes_managed_handles_from_values_and_checks_rebinding() {
        let cases = [
            (
                "A :: { n: Int } f(a: $A) -> Int { <- a.n; } <- f(A { n: 1 });",
                "expected $A, found A",
            ),
            (
                "A :: { n: Int } f(a: A) -> Int { <- a.n; } <- f($A { n: 1 });",
                "expected A, found $A",
            ),
            (
                "A :: { n: Int } a := $A { n: 1 }; a = $A { n: 2 };",
                "cannot assign to immutable binding `a`",
            ),
            (
                "A :: { n: Int } B :: { a: $A } b := B { a: $A { n: 1 } }; b.a = $A { n: 2 };",
                "cannot assign to immutable binding `b`",
            ),
        ];

        for (source, expected) in cases {
            let errors = compile(source, None).unwrap_err();
            assert_eq!(errors[0].message(), expected, "{source}");
        }
    }

    #[test]
    fn updates_through_handles_nested_inside_values() {
        let source = "
            Stats :: { health: Int }
            Player :: { stats: Stats }
            Party :: { leader: $Player }
            player := $Player { stats: Stats { health: 1 } };
            party := Party { leader: player };
            old_stats := player.stats;
            party.leader.stats.health = 40;
            other :~ player;
            other = $Player { stats: Stats { health: 1 } };
            <- player.stats.health + old_stats.health + other.stats.health;
        ";
        let program = compile(source, None).unwrap();

        assert!(matches!(
            Machine::new(program).execute().unwrap(),
            Some(Value::Int(42))
        ));
    }

    #[test]
    fn language_conformance() {
        let cases = [
            (
                "hello-world",
                include_str!("../../../examples/hello-world.on"),
                "Hello, world!\n",
                None,
            ),
            (
                "algorithms",
                include_str!("../../../examples/algorithms.on"),
                "720\n55\n",
                Some(135),
            ),
            (
                "entities",
                include_str!("../../../examples/entities.on"),
                "Alice\n70\ntrue\nfalse\n",
                None,
            ),
            (
                "managed-handles",
                include_str!("../../../examples/managed-handles.on"),
                "80\n80\n",
                None,
            ),
            (
                "bank-account",
                include_str!("../../../examples/bank-account.on"),
                "Ada\n12250\n",
                None,
            ),
            (
                "invoice-total",
                include_str!("../../../examples/invoice-total.on"),
                "1700\n1530\n",
                None,
            ),
            (
                "inventory-reorder",
                include_str!("../../../examples/inventory-reorder.on"),
                "13\n",
                None,
            ),
            (
                "grade-report",
                include_str!("../../../examples/grade-report.on"),
                "Mina\n76\ntrue\n",
                None,
            ),
            (
                "arithmetic",
                include_str!("../../../tests/conformance/arithmetic.on"),
                "8\n-3\n",
                Some(8),
            ),
            (
                "booleans",
                include_str!("../../../tests/conformance/booleans.on"),
                "true\ntrue\ntrue\ntrue\ntrue\n",
                None,
            ),
            (
                "strings",
                include_str!("../../../tests/conformance/strings.on"),
                "hello, 世界\n",
                None,
            ),
            (
                "functions",
                include_str!("../../../tests/conformance/functions.on"),
                "42\n",
                Some(2),
            ),
            (
                "comments-and-statements",
                include_str!("../../../tests/conformance/comments-and-statements.on"),
                "21\n",
                Some(21),
            ),
            (
                "conditional",
                include_str!("../../../tests/conformance/conditional.on"),
                "Passed\n",
                None,
            ),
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
