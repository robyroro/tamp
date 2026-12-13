//! Untyped syntax tree produced by the parser.
//!
//! Every expression carries a [`NodeId`] assigned in parse order. Node ids are
//! unique within one parse and deterministic for a given source text, but they
//! are not stable across edits; stable structural identity is future work
//! (see docs/decisions/0006-structural-representation.md).

use axon_diagnostics::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub functions: Vec<Function>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Ident,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypeExpr {
    Named(Ident),
    Array {
        elem: Box<TypeExpr>,
        len: u64,
        span: Span,
    },
}

impl TypeExpr {
    pub fn span(&self) -> Span {
        match self {
            TypeExpr::Named(i) => i.span,
            TypeExpr::Array { span, .. } => *span,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub tail: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    /// `let x = e;` (immutable) or `var x = e;` (mutable).
    Let {
        mutable: bool,
        name: Ident,
        ty: Option<TypeExpr>,
        init: Expr,
        span: Span,
    },
    /// `place = e;`
    Assign { target: Expr, value: Expr, span: Span },
    /// An expression evaluated for its effect. `semi` records whether it was
    /// terminated by `;` (block-like expressions may omit it).
    Expr { expr: Expr, semi: bool, span: Span },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    AddWrap,
    SubWrap,
    MulWrap,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

/// Operator groups. Operators of different groups never combine without
/// parentheses; see SPECIFICATION.md, "Operators and grouping".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpGroup {
    Additive,
    Multiplicative,
    BitAnd,
    BitOr,
    BitXor,
    Shift,
    Comparison,
    And,
    Or,
}

impl BinaryOp {
    pub fn group(self) -> OpGroup {
        use BinaryOp::*;
        match self {
            Add | Sub | AddWrap | SubWrap => OpGroup::Additive,
            Mul | Div | Rem | MulWrap => OpGroup::Multiplicative,
            BitAnd => OpGroup::BitAnd,
            BitOr => OpGroup::BitOr,
            BitXor => OpGroup::BitXor,
            Shl | Shr => OpGroup::Shift,
            Eq | Ne | Lt | Le | Gt | Ge => OpGroup::Comparison,
            And => OpGroup::And,
            Or => OpGroup::Or,
        }
    }

    pub fn symbol(self) -> &'static str {
        use BinaryOp::*;
        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Rem => "%",
            AddWrap => "+%",
            SubWrap => "-%",
            MulWrap => "*%",
            BitAnd => "&",
            BitOr => "|",
            BitXor => "^",
            Shl => "<<",
            Shr => ">>",
            Eq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            And => "&&",
            Or => "||",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub id: NodeId,
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    /// Integer literal; the value is the literal's magnitude.
    Int(u64),
    /// Float literal; the text is kept so that `f32` contexts can round once,
    /// directly from decimal.
    Float(String),
    Bool(bool),
    Name(String),
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// `name(args)`: a function call, a builtin, or a conversion when `name`
    /// is a scalar type.
    Call {
        callee: Ident,
        args: Vec<Expr>,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    /// `[a, b, c]`
    ArrayList(Vec<Expr>),
    /// `[value; len]`
    ArrayRepeat {
        value: Box<Expr>,
        len: u64,
    },
    Block(Block),
    If {
        cond: Box<Expr>,
        then: Block,
        /// Either another `If` or a `Block` expression.
        els: Option<Box<Expr>>,
    },
    While {
        cond: Box<Expr>,
        body: Block,
    },
    For {
        var: Ident,
        start: Box<Expr>,
        end: Box<Expr>,
        body: Block,
    },
    Return(Option<Box<Expr>>),
    Break,
    Continue,
}

impl ExprKind {
    /// Block-like expressions may stand as statements without a `;`.
    pub fn is_block_like(&self) -> bool {
        matches!(
            self,
            ExprKind::Block(_) | ExprKind::If { .. } | ExprKind::While { .. } | ExprKind::For { .. }
        )
    }
}
