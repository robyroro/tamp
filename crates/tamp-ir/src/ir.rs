//! IR data structures.
//!
//! A function is a list of basic blocks over two kinds of storage:
//!
//! * **locals**: typed, mutable slots (scalars or fixed-size arrays) that live
//!   for the whole call. Parameters are the first locals. All dataflow
//!   between blocks goes through locals.
//! * **temporaries**: SSA values, each defined by exactly one instruction and
//!   used only later in the same block.
//!
//! Keeping temporaries block-local makes the dominance rule trivial to
//! verify, keeps the interpreter simple, and leaves SSA construction across
//! blocks to the backend (Cranelift's `Variable` machinery). Invariants are
//! checked by [`crate::verify`] and documented in
//! docs/architecture/ir.md.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FuncRef(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Local(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Temp(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u32);

/// Scalar types. Booleans are a separate type, not an integer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Bool,
}

impl Type {
    pub fn is_int(self) -> bool {
        !matches!(self, Type::F32 | Type::F64 | Type::Bool)
    }

    pub fn is_float(self) -> bool {
        matches!(self, Type::F32 | Type::F64)
    }

    pub fn is_signed(self) -> bool {
        matches!(self, Type::I8 | Type::I16 | Type::I32 | Type::I64)
    }

    /// Width in bits; `Bool` is stored as one byte.
    pub fn bits(self) -> u32 {
        match self {
            Type::I8 | Type::U8 | Type::Bool => 8,
            Type::I16 | Type::U16 => 16,
            Type::I32 | Type::U32 | Type::F32 => 32,
            Type::I64 | Type::U64 | Type::F64 => 64,
        }
    }

    pub fn bytes(self) -> u32 {
        self.bits() / 8
    }

    /// Smallest and largest value of an integer type.
    pub fn int_range(self) -> (i128, i128) {
        let b = self.bits();
        if self.is_signed() {
            (-(1i128 << (b - 1)), (1i128 << (b - 1)) - 1)
        } else {
            (0, (1i128 << b) - 1)
        }
    }

    /// Reduces `v` to this integer type with two's-complement wrap-around.
    pub fn wrap(self, v: i128) -> i128 {
        let b = self.bits();
        let low = v & ((1i128 << b) - 1);
        if self.is_signed() && (low >> (b - 1)) == 1 {
            low - (1i128 << b)
        } else {
            low
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Type::I8 => "i8",
            Type::I16 => "i16",
            Type::I32 => "i32",
            Type::I64 => "i64",
            Type::U8 => "u8",
            Type::U16 => "u16",
            Type::U32 => "u32",
            Type::U64 => "u64",
            Type::F32 => "f32",
            Type::F64 => "f64",
            Type::Bool => "bool",
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalType {
    Scalar(Type),
    Array(Type, u32),
}

impl fmt::Display for LocalType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LocalType::Scalar(t) => write!(f, "{t}"),
            LocalType::Array(t, n) => write!(f, "[{t};{n}]"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Const {
    /// Integer of the given type; the value is within the type's range.
    Int(Type, i128),
    F32(f32),
    F64(f64),
    Bool(bool),
}

impl Const {
    pub fn ty(self) -> Type {
        match self {
            Const::Int(t, _) => t,
            Const::F32(_) => Type::F32,
            Const::F64(_) => Type::F64,
            Const::Bool(_) => Type::Bool,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnOp {
    /// Integer: checked negation (traps on `MIN`). Float: sign flip.
    Neg,
    /// Bool: logical not. Integer: bitwise complement.
    Not,
}

/// Binary operators. Both operands and the result have the same type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
    /// Checked for integers (trap `integer_overflow`); IEEE for floats.
    Add,
    Sub,
    Mul,
    /// Integers: truncating; traps on zero divisor and on `MIN / -1`.
    Div,
    /// Integers only: remainder with the sign of the dividend; traps like `Div`.
    Rem,
    AddWrap,
    SubWrap,
    MulWrap,
    /// Checked integer `+ - *` that range analysis (`ranges.rs`) proved
    /// cannot overflow. Native code omits the check; the interpreter keeps
    /// it and reports a compiler bug if it fails.
    AddProven,
    SubProven,
    MulProven,
    And,
    Or,
    Xor,
    /// Traps `shift_out_of_range` unless `0 <= b < bits`.
    Shl,
    /// Arithmetic for signed, logical for unsigned; traps like `Shl`.
    Shr,
}

impl BinOp {
    pub fn name(self) -> &'static str {
        match self {
            BinOp::Add => "add",
            BinOp::Sub => "sub",
            BinOp::Mul => "mul",
            BinOp::Div => "div",
            BinOp::Rem => "rem",
            BinOp::AddWrap => "add.wrap",
            BinOp::SubWrap => "sub.wrap",
            BinOp::MulWrap => "mul.wrap",
            BinOp::AddProven => "add.proven",
            BinOp::SubProven => "sub.proven",
            BinOp::MulProven => "mul.proven",
            BinOp::And => "and",
            BinOp::Or => "or",
            BinOp::Xor => "xor",
            BinOp::Shl => "shl",
            BinOp::Shr => "shr",
        }
    }
}

/// Comparisons. Float comparisons are IEEE: every comparison involving NaN is
/// false except `Ne`, which is true.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub fn name(self) -> &'static str {
        match self {
            CmpOp::Eq => "eq",
            CmpOp::Ne => "ne",
            CmpOp::Lt => "lt",
            CmpOp::Le => "le",
            CmpOp::Gt => "gt",
            CmpOp::Ge => "ge",
        }
    }
}

/// Runtime traps. A trap ends the program with exit status 101 and the
/// message `tamp: trap: <name>` on stderr.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrapKind {
    IntegerOverflow = 1,
    DivisionByZero = 2,
    ShiftOutOfRange = 3,
    ConversionOutOfRange = 4,
    IndexOutOfBounds = 5,
    /// The native stack budget would be exceeded by a call. Native code
    /// only: the interpreter reports its own call-depth and memory limits
    /// instead (SPECIFICATION.md §6.7).
    StackOverflow = 6,
}

impl TrapKind {
    pub const ALL: [TrapKind; 6] = [
        TrapKind::IntegerOverflow,
        TrapKind::DivisionByZero,
        TrapKind::ShiftOutOfRange,
        TrapKind::ConversionOutOfRange,
        TrapKind::IndexOutOfBounds,
        TrapKind::StackOverflow,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TrapKind::IntegerOverflow => "integer_overflow",
            TrapKind::DivisionByZero => "division_by_zero",
            TrapKind::ShiftOutOfRange => "shift_out_of_range",
            TrapKind::ConversionOutOfRange => "conversion_out_of_range",
            TrapKind::IndexOutOfBounds => "index_out_of_bounds",
            TrapKind::StackOverflow => "stack_overflow",
        }
    }

    /// Full stderr line written when the trap fires.
    pub fn message(self) -> String {
        format!("tamp: trap: {}\n", self.name())
    }
}

/// Process exit status after a trap.
pub const TRAP_EXIT_STATUS: i32 = 101;

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Temp(Temp),
    /// Array passed by value. Parameters are immutable, so the backend may
    /// pass the caller's storage without copying.
    Array(Local),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inst {
    Const {
        dst: Temp,
        value: Const,
    },
    Unary {
        dst: Temp,
        op: UnOp,
        a: Temp,
    },
    Binary {
        dst: Temp,
        op: BinOp,
        a: Temp,
        b: Temp,
    },
    /// Result type is `Bool`.
    Cmp {
        dst: Temp,
        op: CmpOp,
        a: Temp,
        b: Temp,
    },
    /// Numeric conversion from the type of `a` to the type of `dst`. Integer
    /// targets trap `conversion_out_of_range` if the (truncated) value does
    /// not fit; float targets round to nearest, ties to even. `proven`: range
    /// analysis showed an integer source always fits (see `BinOp::AddProven`).
    Convert {
        dst: Temp,
        a: Temp,
        proven: bool,
    },
    Load {
        dst: Temp,
        local: Local,
    },
    Store {
        local: Local,
        value: Temp,
    },
    /// Traps `index_out_of_bounds` unless `0 <= index < len`. `proven`:
    /// range analysis showed the index is always in bounds.
    LoadElem {
        dst: Temp,
        array: Local,
        index: Temp,
        proven: bool,
    },
    StoreElem {
        array: Local,
        index: Temp,
        value: Temp,
        proven: bool,
    },
    /// Copies every element of `src` into `dst` (same array type).
    CopyArray {
        dst: Local,
        src: Local,
    },
    /// Sets every element of `array` to `value`.
    FillArray {
        array: Local,
        value: Temp,
    },
    Call {
        dst: Option<Temp>,
        func: FuncRef,
        args: Vec<Arg>,
    },
    /// Writes the decimal value (or `true`/`false`) and `\n` to stdout.
    Print {
        value: Temp,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Terminator {
    Jump(BlockId),
    Branch {
        cond: Temp,
        then: BlockId,
        els: BlockId,
    },
    Return(Option<Temp>),
    /// Control never reaches this point; executing it is a compiler bug.
    Unreachable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub insts: Vec<Inst>,
    pub term: Terminator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    /// Number of parameters; parameters are locals `0..param_count`.
    pub param_count: u32,
    pub ret: Option<Type>,
    pub locals: Vec<LocalType>,
    pub temps: Vec<Type>,
    /// Block 0 is the entry block.
    pub blocks: Vec<Block>,
}

impl Function {
    pub fn temp_type(&self, t: Temp) -> Type {
        self.temps[t.0 as usize]
    }

    pub fn local_type(&self, l: Local) -> LocalType {
        self.locals[l.0 as usize]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub funcs: Vec<Function>,
    /// Entry point, if the program has one. Its signature is `() -> ()` or
    /// `() -> i32`.
    pub main: Option<FuncRef>,
}

impl Inst {
    /// Temporary defined by this instruction, if any.
    pub fn def(&self) -> Option<Temp> {
        match self {
            Inst::Const { dst, .. }
            | Inst::Unary { dst, .. }
            | Inst::Binary { dst, .. }
            | Inst::Cmp { dst, .. }
            | Inst::Convert { dst, .. }
            | Inst::Load { dst, .. }
            | Inst::LoadElem { dst, .. } => Some(*dst),
            Inst::Call { dst, .. } => *dst,
            _ => None,
        }
    }

    /// Temporaries read by this instruction, in operand order.
    pub fn uses(&self) -> Vec<Temp> {
        match self {
            Inst::Const { .. } | Inst::Load { .. } | Inst::CopyArray { .. } => vec![],
            Inst::Unary { a, .. } | Inst::Convert { a, .. } => vec![*a],
            Inst::Binary { a, b, .. } | Inst::Cmp { a, b, .. } => vec![*a, *b],
            Inst::Store { value, .. } | Inst::FillArray { value, .. } | Inst::Print { value } => vec![*value],
            Inst::LoadElem { index, .. } => vec![*index],
            Inst::StoreElem { index, value, .. } => vec![*index, *value],
            Inst::Call { args, .. } => args
                .iter()
                .filter_map(|a| match a {
                    Arg::Temp(t) => Some(*t),
                    Arg::Array(_) => None,
                })
                .collect(),
        }
    }

    /// Renames every temporary (defined or used) and local of this instruction.
    pub fn rename(&mut self, t: &dyn Fn(Temp) -> Temp, l: &dyn Fn(Local) -> Local) {
        match self {
            Inst::Const { dst, .. } => *dst = t(*dst),
            Inst::Unary { dst, a, .. } | Inst::Convert { dst, a, .. } => {
                *dst = t(*dst);
                *a = t(*a);
            }
            Inst::Binary { dst, a, b, .. } | Inst::Cmp { dst, a, b, .. } => {
                *dst = t(*dst);
                *a = t(*a);
                *b = t(*b);
            }
            Inst::Load { dst, local } => {
                *dst = t(*dst);
                *local = l(*local);
            }
            Inst::Store { local, value } => {
                *local = l(*local);
                *value = t(*value);
            }
            Inst::LoadElem {
                dst, array, index, ..
            } => {
                *dst = t(*dst);
                *array = l(*array);
                *index = t(*index);
            }
            Inst::StoreElem {
                array, index, value, ..
            } => {
                *array = l(*array);
                *index = t(*index);
                *value = t(*value);
            }
            Inst::CopyArray { dst, src } => {
                *dst = l(*dst);
                *src = l(*src);
            }
            Inst::FillArray { array, value } => {
                *array = l(*array);
                *value = t(*value);
            }
            Inst::Call { dst, args, .. } => {
                *dst = dst.map(t);
                for a in args {
                    match a {
                        Arg::Temp(x) => *x = t(*x),
                        Arg::Array(x) => *x = l(*x),
                    }
                }
            }
            Inst::Print { value } => *value = t(*value),
        }
    }
}

impl Terminator {
    /// Temporary read by this terminator, if any.
    pub fn used(&self) -> Option<Temp> {
        match *self {
            Terminator::Branch { cond, .. } => Some(cond),
            Terminator::Return(r) => r,
            Terminator::Jump(_) | Terminator::Unreachable => None,
        }
    }

    /// Renames the temporary and the block targets of this terminator.
    pub fn rename(&mut self, t: &dyn Fn(Temp) -> Temp, b: &dyn Fn(BlockId) -> BlockId) {
        match self {
            Terminator::Jump(to) => *to = b(*to),
            Terminator::Branch { cond, then, els } => {
                *cond = t(*cond);
                *then = b(*then);
                *els = b(*els);
            }
            Terminator::Return(r) => *r = r.map(t),
            Terminator::Unreachable => {}
        }
    }
}
