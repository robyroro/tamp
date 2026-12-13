//! Typed high-level IR: the syntax tree after name resolution and type
//! checking. Every expression has a type, names are resolved to local or
//! function ids, and conversions, builtins and short-circuit operators are
//! explicit. A HIR program produced without errors satisfies the typing rules
//! of SPECIFICATION.md; lowering relies on that.

use crate::types::{IntTy, Ty};
use tamp_diagnostics::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocalId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FuncId(pub u32);

#[derive(Clone, Debug)]
pub struct Program {
    pub funcs: Vec<Func>,
    pub main: Option<FuncId>,
}

#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub ty: Ty,
    pub mutable: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Func {
    pub name: String,
    /// Parameters are the first `params.len()` locals, in order.
    pub params: Vec<LocalId>,
    pub ret: Ty,
    pub locals: Vec<Local>,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub tail: Option<Box<Expr>>,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Let { local: LocalId, init: Expr },
    Assign { place: Place, value: Expr },
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub enum Place {
    Local(LocalId),
    Elem { array: LocalId, index: Box<Expr> },
}

/// Arithmetic and bitwise operators. `Add`, `Sub`, `Mul`, `Div` and `Rem`
/// trap on overflow, division by zero and `MIN / -1` for integers; the
/// `Wrap` forms wrap. Shifts trap when the amount is not below the bit width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub ty: Ty,
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    /// Integer constant, already range-checked against `ty`.
    Int(i128),
    /// Float constant; for `f32` the value is exactly representable as f32.
    Float(f64),
    Bool(bool),
    Local(LocalId),
    /// Checked integer negation or float negation.
    Neg(Box<Expr>),
    /// Logical not for `bool`, bitwise not for integers.
    Not(Box<Expr>),
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Compare {
        op: CmpOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Short-circuit `&&`.
    And(Box<Expr>, Box<Expr>),
    /// Short-circuit `||`.
    Or(Box<Expr>, Box<Expr>),
    Call {
        func: FuncId,
        args: Vec<Expr>,
    },
    /// Checked conversion of `arg` to `ty`.
    Convert(Box<Expr>),
    /// Builtin `print`: writes the decimal value and a newline to stdout.
    Print(Box<Expr>),
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    ArrayList(Vec<Expr>),
    ArrayRepeat {
        value: Box<Expr>,
        len: u32,
    },
    Block(Block),
    If {
        cond: Box<Expr>,
        then: Block,
        els: Option<Box<Expr>>,
    },
    While {
        cond: Box<Expr>,
        body: Block,
    },
    /// `for var in start..end body`; bounds are evaluated once, in order.
    For {
        var: LocalId,
        ty: IntTy,
        start: Box<Expr>,
        end: Box<Expr>,
        body: Block,
    },
    Return(Option<Box<Expr>>),
    Break,
    Continue,
}
