use std::ops::Range;

use chumsky::span::Spanned;

/// An expression parsed from Oryn source.
#[derive(Clone, Debug)]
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
    Struct {
        name: String,
        span: Range<usize>,
        managed: bool,
        fields: Vec<(String, Range<usize>, Spanned<Expr>)>,
    },
    Field {
        base: Box<Spanned<Expr>>,
        name: String,
        span: Range<usize>,
    },
    Receiver,
    MethodCall {
        base: Box<Spanned<Expr>>,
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
    pub(super) fn chain((first, rest): (SpannedExpr, Vec<(Operator, SpannedExpr)>)) -> SpannedExpr {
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

pub(super) type SpannedExpr = Spanned<Expr>;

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

#[derive(Clone)]
pub(super) struct Binding {
    pub(super) name: String,
    pub(super) span: Range<usize>,
    pub(super) initializer: SpannedExpr,
    pub(super) mutable: bool,
}

#[derive(Clone)]
pub(super) struct Parameter {
    pub(super) name: String,
    pub(super) span: Range<usize>,
    pub(super) kind: TypeName,
}

#[derive(Clone)]
pub(super) struct TypeName {
    pub(super) name: String,
    pub(super) span: Range<usize>,
    pub(super) managed: bool,
}

#[derive(Clone)]
pub(super) struct StructDecl {
    pub(super) name: String,
    pub(super) span: Range<usize>,
    pub(super) fields: Vec<Parameter>,
}

#[derive(Clone)]
pub(super) struct FunctionDecl {
    pub(super) name: String,
    pub(super) span: Range<usize>,
    pub(super) parameters: Vec<Parameter>,
    pub(super) result: TypeName,
    pub(super) body: Block,
}

#[derive(Clone)]
pub(super) struct MethodDecl {
    pub(super) name: String,
    pub(super) span: Range<usize>,
    pub(super) has_receiver: bool,
    pub(super) parameters: Vec<Parameter>,
    pub(super) result: TypeName,
    pub(super) body: Option<Block>,
}

#[derive(Clone)]
pub(super) struct TraitDecl {
    pub(super) name: String,
    pub(super) span: Range<usize>,
    pub(super) fields: Vec<Parameter>,
    pub(super) methods: Vec<MethodDecl>,
}

#[derive(Clone)]
pub(super) struct TraitImpl {
    pub(super) target: TypeName,
    pub(super) alias: Option<TypeName>,
    pub(super) interface: TypeName,
    pub(super) methods: Vec<MethodDecl>,
}

#[derive(Clone)]
pub(super) enum Statement {
    Bind(Binding),
    Assign {
        name: String,
        span: Range<usize>,
        fields: Vec<(String, Range<usize>)>,
        value: SpannedExpr,
    },
    Function(FunctionDecl),
    Struct(StructDecl),
    Trait(TraitDecl),
    TraitImpl(TraitImpl),
    MethodCall(SpannedExpr),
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
    While {
        condition: SpannedExpr,
        body: Block,
    },
}

#[derive(Clone)]
pub(super) struct Block {
    pub(super) statements: Vec<Statement>,
    pub(super) result: Option<SpannedExpr>,
}
