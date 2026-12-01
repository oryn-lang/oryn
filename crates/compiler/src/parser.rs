use std::ops::Range;

use crate::{
    SyntaxError,
    ast::{
        Binding, Block, Expr, FunctionDecl, MethodDecl, Operator, Parameter, SpannedExpr,
        Statement, StructDecl, TraitDecl, TraitImpl, TypeName,
    },
    lexer::{Token, lex},
};
use chumsky::{
    input::{Stream, ValueInput},
    prelude::*,
};

type ParseError<'src> = extra::Err<Rich<'src, Token<'src>>>;

pub(super) fn parse_program(source: &str) -> Result<Block, Vec<SyntaxError>> {
    let tokens = lex(source).map(|(token, span)| (token, SimpleSpan::from(span)));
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
            .then(choice((
                just(Token::Bind).to(false),
                just(Token::BindMut).to(true),
            )))
            .then(expr.clone())
            .then_ignore(just(Token::Semicolon))
            .map(|(((name, span), mutable), initializer)| {
                Statement::Bind(Binding {
                    name,
                    span,
                    initializer,
                    mutable,
                })
            });
        let assignment = name()
            .then(just(Token::Dot).ignore_then(name()).repeated().collect())
            .then_ignore(just(Token::Assign))
            .then(expr.clone())
            .then_ignore(just(Token::Semicolon))
            .map(|(((name, span), fields), value)| Statement::Assign {
                name,
                span,
                fields,
                value,
            });
        let call = name()
            .then(arguments(expr.clone()))
            .then_ignore(just(Token::Semicolon))
            .map(|((name, span), arguments)| Statement::Call {
                name,
                span,
                arguments,
            });
        let method_call = expr
            .clone()
            .then_ignore(just(Token::Semicolon))
            .try_map(|expr, span| match expr.inner {
                Expr::MethodCall { .. } => Ok(Statement::MethodCall(expr)),
                _ => Err(Rich::custom(span, "expected method call")),
            });

        let braced_block = block.delimited_by(just(Token::LeftBrace), just(Token::RightBrace));
        let parameter = name()
            .then_ignore(just(Token::Colon))
            .then(type_name())
            .map(|((name, span), kind)| Parameter { name, span, kind });
        let parameters = parameter
            .clone()
            .separated_by(just(Token::Comma))
            .collect()
            .delimited_by(just(Token::LeftParen), just(Token::RightParen));
        let method_parameters = just(Token::Dot)
            .ignore_then(
                just(Token::Comma)
                    .ignore_then(
                        parameter
                            .clone()
                            .separated_by(just(Token::Comma))
                            .at_least(1)
                            .collect(),
                    )
                    .or_not(),
            )
            .map(|parameters| (true, parameters.unwrap_or_default()))
            .delimited_by(just(Token::LeftParen), just(Token::RightParen))
            .or(parameters.clone().map(|parameters| (false, parameters)));
        let method = name()
            .then(method_parameters)
            .then_ignore(just(Token::Arrow))
            .then(type_name())
            .then(
                braced_block
                    .clone()
                    .map(Some)
                    .or(just(Token::Semicolon).to(None)),
            )
            .map(
                |((((name, span), (has_receiver, parameters)), result), body)| MethodDecl {
                    name,
                    span,
                    has_receiver,
                    parameters,
                    result,
                    body,
                },
            );
        let methods = method
            .clone()
            .repeated()
            .collect()
            .delimited_by(just(Token::LeftBracket), just(Token::RightBracket));
        enum TraitMember {
            Field(Parameter),
            Method(MethodDecl),
        }
        let trait_members = parameter
            .clone()
            .then_ignore(just(Token::Semicolon))
            .map(TraitMember::Field)
            .or(method.map(TraitMember::Method))
            .repeated()
            .collect::<Vec<_>>()
            .delimited_by(just(Token::LeftBracket), just(Token::RightBracket));
        let trait_declaration = name()
            .then_ignore(just(Token::DeclareType))
            .then(trait_members)
            .map(|((name, span), members)| {
                let mut fields = Vec::new();
                let mut methods = Vec::new();
                for member in members {
                    match member {
                        TraitMember::Field(field) => fields.push(field),
                        TraitMember::Method(method) => methods.push(method),
                    }
                }
                Statement::Trait(TraitDecl {
                    name,
                    span,
                    fields,
                    methods,
                })
            });
        let trait_implementation = plain_type_name()
            .then_ignore(just(Token::Plus))
            .then(plain_type_name().then_ignore(just(Token::Colon)).or_not())
            .then(plain_type_name())
            .then(methods)
            .map(|(((target, alias), interface), methods)| {
                Statement::TraitImpl(TraitImpl {
                    target,
                    alias,
                    interface,
                    methods,
                })
            });
        let fields = parameter
            .separated_by(just(Token::Comma))
            .at_least(1)
            .allow_trailing()
            .collect()
            .delimited_by(just(Token::LeftBrace), just(Token::RightBrace));
        let structure = name()
            .then_ignore(just(Token::DeclareType))
            .then(fields)
            .map(|((name, span), fields)| Statement::Struct(StructDecl { name, span, fields }));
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
            .then(just(Token::Else).ignore_then(braced_block.clone()).or_not())
            .map(|((condition, body), els)| Statement::If {
                condition,
                body,
                els,
            });
        let while_loop = just(Token::While)
            .ignore_then(expr.clone())
            .then(braced_block)
            .map(|(condition, body)| Statement::While { condition, body });
        let return_statement = just(Token::Return)
            .ignore_then(expr)
            .then_ignore(just(Token::Semicolon));

        binding
            .or(structure)
            .or(trait_declaration)
            .or(trait_implementation)
            .or(assignment)
            .or(function)
            .or(call)
            .or(conditional)
            .or(while_loop)
            .or(method_call)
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

fn type_name<'src, I>() -> impl Parser<'src, I, TypeName, ParseError<'src>> + Clone
where
    I: ValueInput<'src, Token = Token<'src>, Span = SimpleSpan>,
{
    just(Token::Dollar)
        .or_not()
        .then(name())
        .map(|(prefix, (name, span))| TypeName {
            name,
            span,
            managed: prefix.is_some(),
        })
}

fn plain_type_name<'src, I>() -> impl Parser<'src, I, TypeName, ParseError<'src>> + Clone
where
    I: ValueInput<'src, Token = Token<'src>, Span = SimpleSpan>,
{
    name().map(|(name, span)| TypeName {
        name,
        span,
        managed: false,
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
        // A named field distinguishes a literal from the block after a condition.
        let fields = name()
            .then(just(Token::Dot).ignore_then(name()).or_not())
            .then_ignore(just(Token::Colon))
            .then(expr.clone())
            .map(|(((name, span), field), value)| {
                let (name, span) = match field {
                    Some((field, span)) => (format!("{name}.{field}"), span),
                    None => (name, span),
                };
                (name, span, value)
            })
            .separated_by(just(Token::Comma))
            .at_least(1)
            .allow_trailing()
            .collect()
            .delimited_by(just(Token::LeftBrace), just(Token::RightBrace));
        let structure = just(Token::Dollar).or_not().then(name()).then(fields).map(
            |((prefix, (name, span)), fields)| Expr::Struct {
                name,
                span,
                fields,
                managed: prefix.is_some(),
            },
        );
        let member = just(Token::Dot)
            .ignore_then(name())
            .then(arguments(expr.clone()).or_not())
            .spanned();
        let implicit_member = member.clone().map(|member: Spanned<_>| {
            let start = member.span.start;
            let receiver = Spanned {
                span: (start..start + 1).into(),
                inner: Expr::Receiver,
            };

            member_expression(receiver, member)
        });
        let atom = integer
            .or(string)
            .or(boolean)
            .or(call)
            .or(structure)
            .or(name().map(|(name, span)| Expr::Name { name, span }))
            .or(expr
                .delimited_by(just(Token::LeftParen), just(Token::RightParen))
                .map(|expr: SpannedExpr| expr.inner))
            .spanned()
            .or(implicit_member)
            .foldl(member.repeated(), member_expression)
            .boxed();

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

type Member = ((String, Range<usize>), Option<Vec<SpannedExpr>>);

fn member_expression(base: SpannedExpr, member: Spanned<Member>) -> SpannedExpr {
    let ((name, span), arguments) = member.inner;
    let range = (base.span.start..member.span.end).into();
    let base = Box::new(base);
    let inner = match arguments {
        Some(arguments) => Expr::MethodCall {
            base,
            name,
            span,
            arguments,
        },
        None => Expr::Field { base, name, span },
    };

    Spanned { span: range, inner }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operands(expr: &SpannedExpr, expected: Operator) -> (&SpannedExpr, &SpannedExpr) {
        let Expr::Chain { first, rest } = &expr.inner else {
            panic!("expected {expected:?}, got {:?}", expr.inner);
        };
        let [(operator, right)] = rest.as_slice() else {
            panic!("expected one operator, got {rest:?}");
        };
        assert_eq!(
            std::mem::discriminant(operator),
            std::mem::discriminant(&expected)
        );

        (first, right)
    }

    #[test]
    fn parses_arithmetic_comparison_and_boolean_precedence() {
        let program = parse_program("<- 1 + 2 * 3 < 8 && true || false;")
            .unwrap_or_else(|errors| panic!("{errors:?}"));
        let result = program.result.unwrap();
        let (and, _) = operands(&result, Operator::Or);
        let (comparison, _) = operands(and, Operator::And);
        let (sum, _) = operands(comparison, Operator::Lt);
        let (_, product) = operands(sum, Operator::Add);
        let (left, right) = operands(product, Operator::Mul);
        assert!(matches!(
            (&left.inner, &right.inner),
            (Expr::Int(2), Expr::Int(3))
        ));
    }

    #[test]
    fn rejects_chained_comparisons_at_the_second_operator() {
        let source = "<- 1 < 2 < 3;";
        let Err(errors) = parse_program(source) else {
            panic!("chained comparisons should be rejected");
        };

        assert_eq!(errors[0].span(), 9..10);
    }
}
