//! Name resolution and type checking.
//!
//! Typing is local and bidirectional: an expression is checked against an
//! optional expected type, which only decides the type of untyped literals.
//! There are no implicit conversions. Rules are specified in
//! SPECIFICATION.md, section "Static semantics".

use crate::hir::{self, BinOp, CmpOp, FuncId, LocalId};
use crate::types::{FloatTy, IntTy, Ty};
use axon_diagnostics::{Diagnostic, Edit, Phase, Span, codes};
use axon_syntax::ast::{self, BinaryOp, ExprKind, UnaryOp};
use std::collections::HashMap;

/// Largest array, in bytes. Arrays live on the native stack.
pub const MAX_ARRAY_BYTES: u64 = 64 * 1024;

/// Names that may not be declared by programs.
pub const RESERVED_NAMES: &[&str] = &["print", "_"];

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Report `AXON-E0501` if the program has no `main` function.
    pub require_main: bool,
}

struct Sig {
    params: Vec<Ty>,
    ret: Ty,
}

pub fn check_program(p: &ast::Program, opts: Options) -> (hir::Program, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let mut index: HashMap<String, FuncId> = HashMap::new();
    let mut sigs = Vec::new();

    for f in &p.functions {
        let name = &f.name.name;
        if is_reserved(name) {
            diags.push(
                Diagnostic::error(
                    codes::RESERVED_NAME,
                    Phase::Resolve,
                    format!("`{name}` is reserved and cannot name a function"),
                )
                .with_span(f.name.span),
            );
        } else if index.contains_key(name) {
            diags.push(
                Diagnostic::error(
                    codes::DUPLICATE_FUNCTION,
                    Phase::Resolve,
                    format!("function `{name}` is defined more than once"),
                )
                .with_span(f.name.span),
            );
        } else {
            index.insert(name.clone(), FuncId(sigs.len() as u32));
        }
        let params = f
            .params
            .iter()
            .map(|p| resolve_type(&p.ty, &mut diags, name))
            .collect();
        let ret = match &f.ret {
            None => Ty::Unit,
            Some(t) => {
                let ty = resolve_type(t, &mut diags, name);
                if matches!(ty, Ty::Array(..)) {
                    diags.push(
                        Diagnostic::error(
                            codes::UNSUPPORTED_ARRAY_USE,
                            Phase::Type,
                            "functions cannot return arrays in this version",
                        )
                        .with_span(t.span())
                        .with_function(name.clone()),
                    );
                    Ty::Error
                } else {
                    ty
                }
            }
        };
        sigs.push(Sig { params, ret });
    }

    let mut funcs = Vec::new();
    for (i, f) in p.functions.iter().enumerate() {
        let mut cx = FnCx {
            sigs: &sigs,
            index: &index,
            fname: &f.name.name,
            ret: sigs[i].ret.clone(),
            locals: Vec::new(),
            scopes: vec![HashMap::new()],
            let_keyword: HashMap::new(),
            loop_depth: 0,
            diags: &mut diags,
        };
        let mut params = Vec::new();
        for (p, ty) in f.params.iter().zip(&sigs[i].params) {
            params.push(cx.declare(&p.name, ty.clone(), false, None));
        }
        let ret = sigs[i].ret.clone();
        let body = cx.block(&f.body, Some(&ret));
        let body_ty = body.ty.clone();
        if !compatible(&body_ty, &ret) {
            cx.mismatch_block(&f.body, &ret, &body_ty);
        }
        let locals = cx.locals;
        funcs.push(hir::Func {
            name: f.name.name.clone(),
            params,
            ret,
            locals,
            body,
            span: f.span,
        });
    }

    let main = index.get("main").copied();
    match main {
        Some(id) => {
            let f = &p.functions[id.0 as usize];
            let sig = &sigs[id.0 as usize];
            let ret_ok = matches!(sig.ret, Ty::Unit | Ty::Int(IntTy::I32) | Ty::Error);
            if !f.params.is_empty() || !ret_ok {
                diags.push(
                    Diagnostic::error(
                        codes::INVALID_MAIN,
                        Phase::Type,
                        "`main` must take no parameters and return nothing or `i32`",
                    )
                    .with_span(f.name.span),
                );
            }
        }
        None if opts.require_main => diags.push(Diagnostic::error(
            codes::MISSING_MAIN,
            Phase::Resolve,
            "program has no `main` function",
        )),
        None => {}
    }

    (hir::Program { funcs, main }, diags)
}

fn is_reserved(name: &str) -> bool {
    RESERVED_NAMES.contains(&name) || Ty::scalar_from_name(name).is_some()
}

/// Two types are compatible when a value of `actual` may be used where
/// `expected` is required.
fn compatible(actual: &Ty, expected: &Ty) -> bool {
    actual == expected || matches!(actual, Ty::Never | Ty::Error) || *expected == Ty::Error
}

fn resolve_type(t: &ast::TypeExpr, diags: &mut Vec<Diagnostic>, func: &str) -> Ty {
    match t {
        ast::TypeExpr::Named(id) => match Ty::scalar_from_name(&id.name) {
            Some(ty) => ty,
            None => {
                diags.push(
                    Diagnostic::error(
                        codes::UNKNOWN_TYPE,
                        Phase::Resolve,
                        format!("unknown type `{}`", id.name),
                    )
                    .with_span(id.span)
                    .with_function(func)
                    .with_note("scalar types are i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool"),
                );
                Ty::Error
            }
        },
        ast::TypeExpr::Array { elem, len, span } => {
            let e = resolve_type(elem, diags, func);
            if e == Ty::Error {
                return Ty::Error;
            }
            array_type(e, *len, *span, diags, func)
        }
    }
}

fn array_type(elem: Ty, len: u64, span: Span, diags: &mut Vec<Diagnostic>, func: &str) -> Ty {
    if !elem.is_scalar() {
        diags.push(
            Diagnostic::error(
                codes::INVALID_ARRAY_TYPE,
                Phase::Type,
                format!("array elements must be scalars, found `{elem}`"),
            )
            .with_span(span)
            .with_function(func),
        );
        return Ty::Error;
    }
    let bytes = elem.byte_size().saturating_mul(len);
    if len == 0 || bytes > MAX_ARRAY_BYTES {
        diags.push(
            Diagnostic::error(
                codes::INVALID_ARRAY_TYPE,
                Phase::Type,
                format!("array length {len} is outside the supported range"),
            )
            .with_span(span)
            .with_function(func)
            .with_note(format!(
                "arrays must have at least one element and occupy at most {MAX_ARRAY_BYTES} bytes"
            )),
        );
        return Ty::Error;
    }
    Ty::Array(Box::new(elem), len as u32)
}

/// Whether `e` is *context-typed*: built only from numeric literals, unary
/// `-` and `!`, arithmetic and bitwise operators, and blocks or `if`
/// expressions whose value is context-typed. Such an expression has no type
/// of its own; it takes one from its context (an annotation, a parameter,
/// the other operand of a binary operator, the other branch of an `if`)
/// and defaults to `i64` or `f64` when there is none.
fn is_context_typed(e: &ast::Expr) -> bool {
    use ast::BinaryOp as B;
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) => true,
        ExprKind::Unary { op, operand } => {
            matches!(op, UnaryOp::Neg | UnaryOp::Not) && is_context_typed(operand)
        }
        ExprKind::Binary { op, lhs, rhs } => {
            !matches!(op, B::Eq | B::Ne | B::Lt | B::Le | B::Gt | B::Ge | B::And | B::Or)
                && is_context_typed(lhs)
                && is_context_typed(rhs)
        }
        ExprKind::Block(b) => is_context_typed_block(b),
        ExprKind::If {
            then, els: Some(els), ..
        } => is_context_typed_block(then) && is_context_typed(els),
        _ => false,
    }
}

fn is_context_typed_block(b: &ast::Block) -> bool {
    b.stmts.is_empty() && b.tail.as_deref().is_some_and(is_context_typed)
}

struct FnCx<'a> {
    sigs: &'a [Sig],
    index: &'a HashMap<String, FuncId>,
    fname: &'a str,
    ret: Ty,
    locals: Vec<hir::Local>,
    scopes: Vec<HashMap<String, LocalId>>,
    /// Span of the `let` keyword that declared each immutable local, used to
    /// suggest `var` when such a local is assigned.
    let_keyword: HashMap<LocalId, Span>,
    loop_depth: u32,
    diags: &'a mut Vec<Diagnostic>,
}

fn expr(ty: Ty, kind: hir::ExprKind, span: Span) -> hir::Expr {
    hir::Expr { ty, kind, span }
}

fn error_expr(span: Span) -> hir::Expr {
    expr(Ty::Error, hir::ExprKind::Bool(false), span)
}

impl FnCx<'_> {
    fn emit(&mut self, d: Diagnostic) {
        self.diags.push(d.with_function(self.fname));
    }

    fn lookup(&self, name: &str) -> Option<LocalId> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    fn declare(&mut self, name: &ast::Ident, ty: Ty, mutable: bool, let_kw: Option<Span>) -> LocalId {
        let n = &name.name;
        if is_reserved(n) {
            self.emit(
                Diagnostic::error(codes::RESERVED_NAME, Phase::Resolve, format!("`{n}` is reserved"))
                    .with_span(name.span),
            );
        } else if self.index.contains_key(n) {
            self.emit(
                Diagnostic::error(
                    codes::SHADOWED_NAME,
                    Phase::Resolve,
                    format!("`{n}` is already the name of a function"),
                )
                .with_span(name.span)
                .with_note("locals and functions share one namespace"),
            );
        } else if let Some(prev) = self.lookup(n) {
            let (line_hint, prev_span) = ("declared earlier", self.locals[prev.0 as usize].span);
            self.emit(
                Diagnostic::error(
                    codes::SHADOWED_NAME,
                    Phase::Resolve,
                    format!("`{n}` shadows a visible local of the same name"),
                )
                .with_span(name.span)
                .with_note(format!(
                    "`{n}` is {line_hint} at bytes {}..{}; AXON does not allow shadowing",
                    prev_span.start, prev_span.end
                )),
            );
        }
        let id = LocalId(self.locals.len() as u32);
        self.locals.push(hir::Local {
            name: n.clone(),
            ty,
            mutable,
            span: name.span,
        });
        if let Some(kw) = let_kw {
            self.let_keyword.insert(id, kw);
        }
        self.scopes
            .last_mut()
            .expect("scope stack is never empty")
            .insert(n.clone(), id);
        id
    }

    fn mismatch(&mut self, span: Span, expected: &Ty, actual: &Ty) {
        let mut d = Diagnostic::error(
            codes::TYPE_MISMATCH,
            Phase::Type,
            format!("expected `{expected}`, found `{actual}`"),
        )
        .with_span(span)
        .with_types(expected.to_string(), actual.to_string());
        if expected.is_numeric() && actual.is_numeric() {
            d = d.with_suggestion(
                format!("convert explicitly with `{expected}(...)`"),
                vec![
                    Edit {
                        span: Span::new(span.start, span.start),
                        text: format!("{expected}("),
                    },
                    Edit {
                        span: Span::new(span.end, span.end),
                        text: ")".into(),
                    },
                ],
            );
        }
        self.emit(d);
    }

    /// Reports a block whose type differs from `expected`, with a targeted
    /// hint when a trailing `;` discarded the intended value.
    fn mismatch_block(&mut self, b: &ast::Block, expected: &Ty, actual: &Ty) {
        if *actual == Ty::Unit
            && b.tail.is_none()
            && let Some(ast::Stmt::Expr { semi: true, span, .. }) = b.stmts.last()
        {
            let semi = Span::new(span.end - 1, span.end);
            let d = Diagnostic::error(
                codes::TYPE_MISMATCH,
                Phase::Type,
                format!("expected `{expected}`, found `()`: the block has no final expression"),
            )
            .with_span(semi)
            .with_types(expected.to_string(), "()")
            .with_suggestion(
                "remove the `;` so the last expression becomes the block's value",
                vec![Edit {
                    span: semi,
                    text: String::new(),
                }],
            );
            self.emit(d);
            return;
        }
        let span = b.tail.as_ref().map_or(b.span, |t| t.span);
        self.mismatch(span, expected, actual);
    }

    fn coerce(&mut self, e: hir::Expr, expected: &Ty) -> hir::Expr {
        if compatible(&e.ty, expected) {
            e
        } else {
            self.mismatch(e.span, expected, &e.ty);
            hir::Expr { ty: Ty::Error, ..e }
        }
    }

    fn block(&mut self, b: &ast::Block, expected: Option<&Ty>) -> hir::Block {
        self.scopes.push(HashMap::new());
        let mut stmts = Vec::new();
        let mut diverges = false;
        for s in &b.stmts {
            let s = self.stmt(s);
            let ty = match &s {
                hir::Stmt::Let { init, .. } => &init.ty,
                hir::Stmt::Assign { value, .. } => &value.ty,
                hir::Stmt::Expr(e) => &e.ty,
            };
            diverges |= *ty == Ty::Never;
            stmts.push(s);
        }
        let tail = b.tail.as_ref().map(|t| Box::new(self.expr(t, expected)));
        self.scopes.pop();
        let ty = match &tail {
            Some(t) => t.ty.clone(),
            None if diverges => Ty::Never,
            None => Ty::Unit,
        };
        hir::Block { stmts, tail, ty }
    }

    fn stmt(&mut self, s: &ast::Stmt) -> hir::Stmt {
        match s {
            ast::Stmt::Let {
                mutable,
                name,
                ty,
                init,
                span,
            } => {
                let annotated = ty.as_ref().map(|t| resolve_type(t, self.diags, self.fname));
                let mut init = self.expr(init, annotated.as_ref());
                if let Some(t) = &annotated {
                    init = self.coerce(init, t);
                }
                let local_ty = annotated.unwrap_or_else(|| init.ty.clone());
                if matches!(local_ty, Ty::Unit | Ty::Never) {
                    self.emit(
                        Diagnostic::error(
                            codes::TYPE_MISMATCH,
                            Phase::Type,
                            format!("cannot bind a value of type `{local_ty}`"),
                        )
                        .with_span(init.span)
                        .with_types("a scalar or array value", local_ty.to_string()),
                    );
                }
                let kw = (!mutable).then(|| Span::new(span.start, span.start + 3));
                let local = self.declare(name, local_ty, *mutable, kw);
                hir::Stmt::Let { local, init }
            }
            ast::Stmt::Assign { target, value, .. } => self.assign(target, value),
            ast::Stmt::Expr { expr, semi, span } => {
                let e = self.expr(expr, None);
                let unit_like = matches!(e.ty, Ty::Unit | Ty::Never | Ty::Error);
                if !*semi && !unit_like {
                    self.emit(
                        Diagnostic::error(
                            codes::NON_UNIT_STATEMENT,
                            Phase::Type,
                            format!("this `{}` produces a value but is used as a statement", e.ty),
                        )
                        .with_span(*span)
                        .with_note("move it to the end of the block to use it as the block's value"),
                    );
                } else if *semi && !unit_like && !matches!(e.kind, hir::ExprKind::Call { .. }) {
                    self.emit(
                        Diagnostic::error(
                            codes::UNUSED_VALUE,
                            Phase::Type,
                            format!("value of type `{}` is computed and discarded", e.ty),
                        )
                        .with_span(e.span)
                        .with_note("only function call results may be discarded"),
                    );
                }
                hir::Stmt::Expr(e)
            }
        }
    }

    fn assign_target_local(&mut self, name: &str, span: Span) -> Option<LocalId> {
        let Some(id) = self.lookup(name) else {
            self.unknown_name(name, span);
            return None;
        };
        if !self.locals[id.0 as usize].mutable {
            let mut d = Diagnostic::error(
                codes::ASSIGN_TO_IMMUTABLE,
                Phase::Type,
                format!("cannot assign to immutable local `{name}`"),
            )
            .with_span(span);
            if let Some(kw) = self.let_keyword.get(&id) {
                d = d.with_suggestion(
                    "declare it with `var`",
                    vec![Edit {
                        span: *kw,
                        text: "var".into(),
                    }],
                );
            } else {
                d = d.with_note("parameters and `for` variables are immutable; copy the value into a `var`");
            }
            self.emit(d);
        }
        Some(id)
    }

    fn assign(&mut self, target: &ast::Expr, value: &ast::Expr) -> hir::Stmt {
        match &target.kind {
            ExprKind::Name(n) => {
                let id = self.assign_target_local(n, target.span);
                let ty = id.map_or(Ty::Error, |id| self.locals[id.0 as usize].ty.clone());
                let v = self.expr(value, Some(&ty));
                let v = self.coerce(v, &ty);
                hir::Stmt::Assign {
                    place: hir::Place::Local(id.unwrap_or(LocalId(u32::MAX))),
                    value: v,
                }
            }
            ExprKind::Index { base, index } => {
                let ExprKind::Name(n) = &base.kind else {
                    self.emit(
                        Diagnostic::error(
                            codes::UNSUPPORTED_ARRAY_USE,
                            Phase::Type,
                            "element assignment requires a local array variable on the left of `[`",
                        )
                        .with_span(base.span),
                    );
                    let v = self.expr(value, None);
                    return hir::Stmt::Expr(error_expr(v.span));
                };
                let id = self.assign_target_local(n, base.span);
                let arr_ty = id.map_or(Ty::Error, |id| self.locals[id.0 as usize].ty.clone());
                let elem = match &arr_ty {
                    Ty::Array(e, _) => (**e).clone(),
                    Ty::Error => Ty::Error,
                    other => {
                        let other = other.clone();
                        self.emit(
                            Diagnostic::error(
                                codes::INVALID_OPERAND,
                                Phase::Type,
                                format!("cannot index into a value of type `{other}`"),
                            )
                            .with_span(base.span),
                        );
                        Ty::Error
                    }
                };
                let idx = self.index_expr(index);
                let v = self.expr(value, Some(&elem));
                let v = self.coerce(v, &elem);
                hir::Stmt::Assign {
                    place: hir::Place::Elem {
                        array: id.unwrap_or(LocalId(u32::MAX)),
                        index: Box::new(idx),
                    },
                    value: v,
                }
            }
            _ => unreachable!("parser only produces names and index expressions as targets"),
        }
    }

    fn index_expr(&mut self, index: &ast::Expr) -> hir::Expr {
        let idx = self.expr(index, None);
        if !matches!(idx.ty, Ty::Int(_) | Ty::Never | Ty::Error) {
            let actual = idx.ty.clone();
            self.emit(
                Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    Phase::Type,
                    format!("array index must be an integer, found `{actual}`"),
                )
                .with_span(idx.span)
                .with_types("an integer type", actual.to_string()),
            );
            return hir::Expr { ty: Ty::Error, ..idx };
        }
        idx
    }

    fn unknown_name(&mut self, name: &str, span: Span) {
        let mut d = Diagnostic::error(
            codes::UNKNOWN_NAME,
            Phase::Resolve,
            format!("unknown name `{name}`"),
        )
        .with_span(span);
        if self.index.contains_key(name) {
            d = d.with_note(format!(
                "`{name}` is a function; functions are not values, call it as `{name}(...)`"
            ));
        } else if Ty::scalar_from_name(name).is_some() {
            d = d.with_note(format!(
                "`{name}` is a type; convert a value with `{name}(value)`"
            ));
        }
        self.emit(d);
    }

    fn int_literal(&mut self, v: i128, span: Span, expected: Option<&Ty>) -> hir::Expr {
        let t = match expected {
            Some(Ty::Int(t)) => *t,
            Some(Ty::Float(f)) => {
                let f = *f;
                self.emit(
                    Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        Phase::Type,
                        format!("expected `{}`, found an integer literal", f.name()),
                    )
                    .with_span(span)
                    .with_types(f.name(), "integer literal")
                    .with_note("float literals need a fractional part, for example `1.0`"),
                );
                return error_expr(span);
            }
            _ => IntTy::I64,
        };
        if !t.contains(v) {
            self.emit(
                Diagnostic::error(
                    codes::LITERAL_OUT_OF_RANGE,
                    Phase::Type,
                    format!("literal {v} does not fit in `{}`", t.name()),
                )
                .with_span(span)
                .with_note(format!("`{}` holds {}..={}", t.name(), t.min(), t.max())),
            );
            return error_expr(span);
        }
        expr(Ty::Int(t), hir::ExprKind::Int(v), span)
    }

    fn float_literal(&mut self, text: &str, span: Span, expected: Option<&Ty>) -> hir::Expr {
        let (ty, value) = match expected {
            Some(Ty::Float(FloatTy::F32)) => {
                let v: f32 = text.parse().expect("lexer guarantees float syntax");
                (FloatTy::F32, f64::from(v))
            }
            _ => (
                FloatTy::F64,
                text.parse::<f64>().expect("lexer guarantees float syntax"),
            ),
        };
        if value.is_infinite() {
            self.emit(
                Diagnostic::error(
                    codes::LITERAL_OUT_OF_RANGE,
                    Phase::Type,
                    format!("float literal overflows `{}`", ty.name()),
                )
                .with_span(span),
            );
            return error_expr(span);
        }
        expr(Ty::Float(ty), hir::ExprKind::Float(value), span)
    }

    /// Checks two operands that must have the same type. An untyped literal
    /// takes its type from the other operand.
    fn operands(
        &mut self,
        lhs: &ast::Expr,
        rhs: &ast::Expr,
        expected: Option<&Ty>,
    ) -> (hir::Expr, hir::Expr, Ty) {
        let usable = |t: &Ty| (!matches!(t, Ty::Never | Ty::Error)).then(|| t.clone());
        let (l, r) = if is_context_typed(lhs) && !is_context_typed(rhs) {
            let r = self.expr(rhs, expected);
            let hint = usable(&r.ty).or_else(|| expected.cloned());
            (self.expr(lhs, hint.as_ref()), r)
        } else {
            let l = self.expr(lhs, expected);
            let hint = usable(&l.ty).or_else(|| expected.cloned());
            let r = self.expr(rhs, hint.as_ref());
            (l, r)
        };
        let ty = match (&l.ty, &r.ty) {
            (Ty::Error, _) | (_, Ty::Error) => Ty::Error,
            (Ty::Never, _) | (_, Ty::Never) => Ty::Never,
            (a, b) if a == b => a.clone(),
            (a, b) => {
                let (a, b) = (a.clone(), b.clone());
                self.mismatch(r.span, &a, &b);
                Ty::Error
            }
        };
        (l, r, ty)
    }

    fn invalid_operand(&mut self, span: Span, op: &str, ty: &Ty, note: Option<&str>) {
        let mut d = Diagnostic::error(
            codes::INVALID_OPERAND,
            Phase::Type,
            format!("operator `{op}` is not defined for `{ty}`"),
        )
        .with_span(span);
        if let Some(n) = note {
            d = d.with_note(n);
        }
        self.emit(d);
    }

    fn expr(&mut self, e: &ast::Expr, expected: Option<&Ty>) -> hir::Expr {
        let span = e.span;
        match &e.kind {
            ExprKind::Int(v) => self.int_literal(i128::from(*v), span, expected),
            ExprKind::Float(t) => self.float_literal(t, span, expected),
            ExprKind::Bool(b) => expr(Ty::Bool, hir::ExprKind::Bool(*b), span),
            ExprKind::Name(n) => match self.lookup(n) {
                Some(id) => expr(
                    self.locals[id.0 as usize].ty.clone(),
                    hir::ExprKind::Local(id),
                    span,
                ),
                None => {
                    self.unknown_name(n, span);
                    error_expr(span)
                }
            },
            ExprKind::Unary { op, operand } => self.unary(*op, operand, span, expected),
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs, span, expected),
            ExprKind::Call { callee, args } => self.call(callee, args, span),
            ExprKind::Index { base, index } => {
                let b = self.expr(base, None);
                let idx = self.index_expr(index);
                let ty = match &b.ty {
                    Ty::Array(elem, _) => (**elem).clone(),
                    Ty::Never => Ty::Never,
                    Ty::Error => Ty::Error,
                    other => {
                        let other = other.clone();
                        self.emit(
                            Diagnostic::error(
                                codes::INVALID_OPERAND,
                                Phase::Type,
                                format!("cannot index into a value of type `{other}`"),
                            )
                            .with_span(b.span),
                        );
                        Ty::Error
                    }
                };
                let ty = if idx.ty == Ty::Never { Ty::Never } else { ty };
                expr(
                    ty,
                    hir::ExprKind::Index {
                        base: Box::new(b),
                        index: Box::new(idx),
                    },
                    span,
                )
            }
            ExprKind::ArrayList(items) => {
                let elem_expected = match expected {
                    Some(Ty::Array(el, _)) => Some((**el).clone()),
                    _ => None,
                };
                let first = self.expr(&items[0], elem_expected.as_ref());
                let elem = first.ty.clone();
                let mut out = vec![first];
                for it in &items[1..] {
                    let x = self.expr(it, Some(&elem));
                    out.push(self.coerce(x, &elem));
                }
                let ty = if matches!(elem, Ty::Error | Ty::Never) {
                    elem
                } else {
                    array_type(elem, items.len() as u64, span, self.diags, self.fname)
                };
                expr(ty, hir::ExprKind::ArrayList(out), span)
            }
            ExprKind::ArrayRepeat { value, len } => {
                let elem_expected = match expected {
                    Some(Ty::Array(el, _)) => Some((**el).clone()),
                    _ => None,
                };
                let v = self.expr(value, elem_expected.as_ref());
                let ty = if matches!(v.ty, Ty::Error | Ty::Never) {
                    v.ty.clone()
                } else {
                    array_type(v.ty.clone(), *len, span, self.diags, self.fname)
                };
                let n = if let Ty::Array(_, n) = &ty { *n } else { 0 };
                expr(
                    ty,
                    hir::ExprKind::ArrayRepeat {
                        value: Box::new(v),
                        len: n,
                    },
                    span,
                )
            }
            ExprKind::Block(b) => {
                let b = self.block(b, expected);
                expr(b.ty.clone(), hir::ExprKind::Block(b), span)
            }
            ExprKind::If { cond, then, els } => {
                let c = self.expr(cond, Some(&Ty::Bool));
                let c = self.coerce(c, &Ty::Bool);
                // As for binary operands: when there is no expected type and
                // only the `then` branch is context-typed, the `else` branch
                // is checked first so that `then` takes its type.
                let early_else = match els {
                    Some(e) if expected.is_none() && is_context_typed_block(then) && !is_context_typed(e) => {
                        Some(self.expr(e, None))
                    }
                    _ => None,
                };
                let hint = early_else
                    .as_ref()
                    .and_then(|x| (!matches!(x.ty, Ty::Never | Ty::Error)).then(|| x.ty.clone()));
                let t = self.block(then, expected.or(hint.as_ref()));
                let hint = (!matches!(t.ty, Ty::Never | Ty::Error)).then(|| t.ty.clone());
                let (ty, els) = match els {
                    None => {
                        if !matches!(t.ty, Ty::Unit | Ty::Never | Ty::Error) {
                            let tt = t.ty.clone();
                            self.emit(
                                Diagnostic::error(
                                    codes::TYPE_MISMATCH,
                                    Phase::Type,
                                    format!("`if` without `else` must have type `()`, found `{tt}`"),
                                )
                                .with_span(then.span)
                                .with_types("()", tt.to_string())
                                .with_note("add an `else` branch, or end the branch with `;`"),
                            );
                        }
                        (Ty::Unit, None)
                    }
                    Some(e) => {
                        let x = match early_else {
                            Some(x) => x,
                            None => self.expr(e, expected.or(hint.as_ref())),
                        };
                        let ty = match (&t.ty, &x.ty) {
                            (Ty::Error, _) | (_, Ty::Error) => Ty::Error,
                            (Ty::Never, b) => b.clone(),
                            (a, Ty::Never) => a.clone(),
                            (a, b) if a == b => a.clone(),
                            (a, b) => {
                                let (a, b) = (a.clone(), b.clone());
                                self.mismatch(x.span, &a, &b);
                                Ty::Error
                            }
                        };
                        (ty, Some(Box::new(x)))
                    }
                };
                let ty = if c.ty == Ty::Never { Ty::Never } else { ty };
                expr(
                    ty,
                    hir::ExprKind::If {
                        cond: Box::new(c),
                        then: t,
                        els,
                    },
                    span,
                )
            }
            ExprKind::While { cond, body } => {
                let c = self.expr(cond, Some(&Ty::Bool));
                let c = self.coerce(c, &Ty::Bool);
                self.loop_depth += 1;
                let b = self.block(body, Some(&Ty::Unit));
                self.loop_depth -= 1;
                self.loop_body_unit(&b, body.span);
                expr(
                    Ty::Unit,
                    hir::ExprKind::While {
                        cond: Box::new(c),
                        body: b,
                    },
                    span,
                )
            }
            ExprKind::For {
                var,
                start,
                end,
                body,
            } => {
                let (s, en, ty) = self.operands(start, end, None);
                let int_ty = match &ty {
                    Ty::Int(t) => Some(*t),
                    Ty::Error | Ty::Never => None,
                    other => {
                        let other = other.clone();
                        self.emit(
                            Diagnostic::error(
                                codes::TYPE_MISMATCH,
                                Phase::Type,
                                format!("range bounds must be integers, found `{other}`"),
                            )
                            .with_span(s.span.to(en.span))
                            .with_types("an integer type", other.to_string()),
                        );
                        None
                    }
                };
                self.scopes.push(HashMap::new());
                let var_ty = int_ty.map_or(Ty::Error, Ty::Int);
                let v = self.declare(var, var_ty, false, None);
                self.loop_depth += 1;
                let b = self.block(body, Some(&Ty::Unit));
                self.loop_depth -= 1;
                self.scopes.pop();
                self.loop_body_unit(&b, body.span);
                expr(
                    Ty::Unit,
                    hir::ExprKind::For {
                        var: v,
                        ty: int_ty.unwrap_or(IntTy::I64),
                        start: Box::new(s),
                        end: Box::new(en),
                        body: b,
                    },
                    span,
                )
            }
            ExprKind::Return(v) => {
                let ret = self.ret.clone();
                let value = match v {
                    Some(v) => {
                        let x = self.expr(v, Some(&ret));
                        Some(Box::new(self.coerce(x, &ret)))
                    }
                    None => {
                        if !compatible(&Ty::Unit, &ret) {
                            self.mismatch(span, &ret, &Ty::Unit);
                        }
                        None
                    }
                };
                expr(Ty::Never, hir::ExprKind::Return(value), span)
            }
            ExprKind::Break | ExprKind::Continue => {
                let is_break = matches!(e.kind, ExprKind::Break);
                if self.loop_depth == 0 {
                    let kw = if is_break { "break" } else { "continue" };
                    self.emit(
                        Diagnostic::error(
                            codes::LOOP_CONTROL_OUTSIDE_LOOP,
                            Phase::Resolve,
                            format!("`{kw}` outside of a loop"),
                        )
                        .with_span(span),
                    );
                }
                let kind = if is_break {
                    hir::ExprKind::Break
                } else {
                    hir::ExprKind::Continue
                };
                expr(Ty::Never, kind, span)
            }
        }
    }

    fn loop_body_unit(&mut self, b: &hir::Block, span: Span) {
        if !matches!(b.ty, Ty::Unit | Ty::Never | Ty::Error) {
            let t = b.ty.clone();
            self.emit(
                Diagnostic::error(
                    codes::NON_UNIT_STATEMENT,
                    Phase::Type,
                    format!("loop body must have type `()`, found `{t}`"),
                )
                .with_span(span),
            );
        }
    }

    fn unary(&mut self, op: UnaryOp, operand: &ast::Expr, span: Span, expected: Option<&Ty>) -> hir::Expr {
        if op == UnaryOp::Neg {
            match &operand.kind {
                ExprKind::Int(v) => return self.int_literal(-i128::from(*v), span, expected),
                ExprKind::Float(t) => return self.float_literal(&format!("-{t}"), span, expected),
                _ => {}
            }
        }
        let pass = expected.filter(|t| t.is_numeric() || **t == Ty::Bool);
        let x = self.expr(operand, pass);
        let ty = x.ty.clone();
        match (op, &ty) {
            (_, Ty::Never | Ty::Error) => {}
            (UnaryOp::Neg, Ty::Int(t)) if t.signed() => {}
            (UnaryOp::Neg, Ty::Float(_)) => {}
            (UnaryOp::Neg, Ty::Int(_)) => {
                self.invalid_operand(
                    span,
                    "-",
                    &ty,
                    Some("unsigned values cannot be negated; use `0-%x` for wrapping negation"),
                );
                return error_expr(span);
            }
            (UnaryOp::Not, Ty::Bool | Ty::Int(_)) => {}
            _ => {
                let sym = if op == UnaryOp::Neg { "-" } else { "!" };
                self.invalid_operand(span, sym, &ty, None);
                return error_expr(span);
            }
        }
        let kind = match op {
            UnaryOp::Neg => hir::ExprKind::Neg(Box::new(x)),
            UnaryOp::Not => hir::ExprKind::Not(Box::new(x)),
        };
        expr(ty, kind, span)
    }

    fn binary(
        &mut self,
        op: BinaryOp,
        lhs: &ast::Expr,
        rhs: &ast::Expr,
        span: Span,
        expected: Option<&Ty>,
    ) -> hir::Expr {
        use BinaryOp as B;
        if matches!(op, B::And | B::Or) {
            let l = self.expr(lhs, Some(&Ty::Bool));
            let l = self.coerce(l, &Ty::Bool);
            let r = self.expr(rhs, Some(&Ty::Bool));
            let r = self.coerce(r, &Ty::Bool);
            let ty = if l.ty == Ty::Never { Ty::Never } else { Ty::Bool };
            let kind = if op == B::And {
                hir::ExprKind::And(Box::new(l), Box::new(r))
            } else {
                hir::ExprKind::Or(Box::new(l), Box::new(r))
            };
            return expr(ty, kind, span);
        }
        let cmp = match op {
            B::Eq => Some(CmpOp::Eq),
            B::Ne => Some(CmpOp::Ne),
            B::Lt => Some(CmpOp::Lt),
            B::Le => Some(CmpOp::Le),
            B::Gt => Some(CmpOp::Gt),
            B::Ge => Some(CmpOp::Ge),
            _ => None,
        };
        if let Some(c) = cmp {
            let (l, r, ty) = self.operands(lhs, rhs, None);
            let ok = match c {
                CmpOp::Eq | CmpOp::Ne => ty.is_scalar(),
                _ => ty.is_numeric(),
            };
            if !ok && !matches!(ty, Ty::Error | Ty::Never) {
                self.invalid_operand(span, op.symbol(), &ty, None);
                return error_expr(span);
            }
            let result = if ty == Ty::Never { Ty::Never } else { Ty::Bool };
            return expr(
                result,
                hir::ExprKind::Compare {
                    op: c,
                    lhs: Box::new(l),
                    rhs: Box::new(r),
                },
                span,
            );
        }
        let bop = match op {
            B::Add => BinOp::Add,
            B::Sub => BinOp::Sub,
            B::Mul => BinOp::Mul,
            B::Div => BinOp::Div,
            B::Rem => BinOp::Rem,
            B::AddWrap => BinOp::AddWrap,
            B::SubWrap => BinOp::SubWrap,
            B::MulWrap => BinOp::MulWrap,
            B::BitAnd => BinOp::BitAnd,
            B::BitOr => BinOp::BitOr,
            B::BitXor => BinOp::BitXor,
            B::Shl => BinOp::Shl,
            B::Shr => BinOp::Shr,
            _ => unreachable!("comparison and logical operators handled above"),
        };
        let pass = expected.filter(|t| t.is_numeric());
        let (l, r, ty) = self.operands(lhs, rhs, pass);
        let ok = match bop {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => ty.is_numeric(),
            _ => matches!(ty, Ty::Int(_)),
        };
        if !ok && !matches!(ty, Ty::Error | Ty::Never) {
            let note = (bop == BinOp::Rem && matches!(ty, Ty::Float(_)))
                .then_some("floating-point remainder is not supported in this version");
            self.invalid_operand(span, op.symbol(), &ty, note);
            return error_expr(span);
        }
        expr(
            ty,
            hir::ExprKind::Binary {
                op: bop,
                lhs: Box::new(l),
                rhs: Box::new(r),
            },
            span,
        )
    }

    fn arg_count(&mut self, span: Span, what: &str, expected: usize, found: usize) {
        self.emit(
            Diagnostic::error(
                codes::ARGUMENT_COUNT,
                Phase::Type,
                format!("{what} takes {expected} argument(s), {found} given"),
            )
            .with_span(span)
            .with_types(expected.to_string(), found.to_string()),
        );
    }

    fn call(&mut self, callee: &ast::Ident, args: &[ast::Expr], span: Span) -> hir::Expr {
        let name = callee.name.as_str();
        if let Some(target) = Ty::scalar_from_name(name) {
            if args.len() != 1 {
                self.arg_count(span, &format!("conversion `{name}`"), 1, args.len());
                return error_expr(span);
            }
            let arg = &args[0];
            // A literal converted to a numeric type of its own kind is just a
            // typed literal, checked at compile time.
            let literal_kind_matches = match (&target, &arg.kind) {
                (Ty::Int(_), _) => matches!(literal_kind(arg), Some(LitKind::Int)),
                (Ty::Float(_), _) => matches!(literal_kind(arg), Some(LitKind::Float)),
                _ => false,
            };
            if literal_kind_matches {
                let mut x = self.expr(arg, Some(&target));
                x.span = span;
                return x;
            }
            let x = self.expr(arg, None);
            if matches!(x.ty, Ty::Never | Ty::Error) {
                return x;
            }
            if !(x.ty.is_numeric() && target.is_numeric()) {
                let from = x.ty.clone();
                let mut d = Diagnostic::error(
                    codes::INVALID_CONVERSION,
                    Phase::Type,
                    format!("cannot convert `{from}` to `{target}`"),
                )
                .with_span(span)
                .with_types(target.to_string(), from.to_string());
                if from == Ty::Bool {
                    d = d.with_note("write `if b{1}else{0}` to turn a bool into a number");
                } else if target == Ty::Bool {
                    d = d.with_note("compare instead, for example `x!=0`");
                }
                self.emit(d);
                return error_expr(span);
            }
            if x.ty == target {
                return x;
            }
            return expr(target, hir::ExprKind::Convert(Box::new(x)), span);
        }
        if name == "print" {
            if args.len() != 1 {
                self.arg_count(span, "`print`", 1, args.len());
                return error_expr(span);
            }
            let x = self.expr(&args[0], None);
            match &x.ty {
                Ty::Int(_) | Ty::Bool | Ty::Never | Ty::Error => {}
                other => {
                    let other = other.clone();
                    let mut d = Diagnostic::error(
                        codes::UNSUPPORTED_PRINT_TYPE,
                        Phase::Type,
                        format!("`print` does not support `{other}`"),
                    )
                    .with_span(x.span);
                    if matches!(other, Ty::Float(_)) {
                        d = d.with_note("float formatting is not implemented in this version");
                    }
                    self.emit(d);
                    return error_expr(span);
                }
            }
            return expr(Ty::Unit, hir::ExprKind::Print(Box::new(x)), span);
        }
        let Some(&fid) = self.index.get(name) else {
            let mut d = Diagnostic::error(
                codes::UNKNOWN_FUNCTION,
                Phase::Resolve,
                format!("unknown function `{name}`"),
            )
            .with_span(callee.span);
            if self.lookup(name).is_some() {
                d = d.with_note(format!("`{name}` is a local variable, not a function"));
            }
            self.emit(d);
            for a in args {
                self.expr(a, None);
            }
            return error_expr(span);
        };
        let sig = &self.sigs[fid.0 as usize];
        let (params, ret) = (sig.params.clone(), sig.ret.clone());
        if params.len() != args.len() {
            self.arg_count(span, &format!("function `{name}`"), params.len(), args.len());
            for a in args {
                self.expr(a, None);
            }
            return error_expr(span);
        }
        let mut out = Vec::new();
        let mut diverges = false;
        for (a, p) in args.iter().zip(&params) {
            let x = self.expr(a, Some(p));
            let x = self.coerce(x, p);
            diverges |= x.ty == Ty::Never;
            out.push(x);
        }
        let ty = if diverges { Ty::Never } else { ret };
        expr(ty, hir::ExprKind::Call { func: fid, args: out }, span)
    }
}

enum LitKind {
    Int,
    Float,
}

fn literal_kind(e: &ast::Expr) -> Option<LitKind> {
    match &e.kind {
        ExprKind::Int(_) => Some(LitKind::Int),
        ExprKind::Float(_) => Some(LitKind::Float),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            operand,
        } => literal_kind(operand),
        _ => None,
    }
}
