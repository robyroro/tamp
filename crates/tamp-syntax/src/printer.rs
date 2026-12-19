//! Canonical printer.
//!
//! [`Style::Compact`] is the canonical serialization: one function per line,
//! no optional whitespace, and the minimum parentheses the grammar requires.
//! [`Style::Pretty`] is an indented layout for human review. Both re-parse to
//! the same syntax tree (ignoring spans and node ids), which the tests check.
//! Comments are not part of the syntax tree and are not printed.

use crate::ast::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Compact,
    Pretty,
}

pub fn print_program(p: &Program, style: Style) -> String {
    let mut pr = Printer {
        out: String::new(),
        style,
        indent: 0,
    };
    for (i, f) in p.functions.iter().enumerate() {
        if i > 0 && style == Style::Pretty {
            pr.out.push('\n');
        }
        pr.function(f);
        pr.out.push('\n');
    }
    pr.out
}

/// Prints a single expression in canonical compact form.
pub fn print_expr(e: &Expr) -> String {
    let mut pr = Printer {
        out: String::new(),
        style: Style::Compact,
        indent: 0,
    };
    pr.expr(e);
    pr.out
}

struct Printer {
    out: String,
    style: Style,
    indent: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

fn tier(g: OpGroup) -> u8 {
    match g {
        OpGroup::And | OpGroup::Or => 0,
        OpGroup::Comparison => 1,
        _ => 2,
    }
}

/// Whether `child`, appearing as the `side` operand of a binary operator in
/// group `parent`, must be parenthesized to parse back to the same tree.
fn needs_parens(child: &Expr, parent: OpGroup, side: Side) -> bool {
    match &child.kind {
        ExprKind::Binary { op, .. } => {
            let g = op.group();
            let (ct, pt) = (tier(g), tier(parent));
            if ct != pt {
                return ct < pt;
            }
            if g == OpGroup::Comparison {
                return true;
            }
            if g == parent {
                return side == Side::Right;
            }
            // A product inside a sum needs no parentheses on either side
            // (decision 0016); every other mix of groups does.
            !(g == OpGroup::Multiplicative && parent == OpGroup::Additive)
        }
        ExprKind::Return(_) => true,
        _ => false,
    }
}

/// Whether the leftmost token of `e` would begin a block-like expression, so
/// that `e` cannot start a statement without parentheses.
fn starts_with_block_like(e: &Expr) -> bool {
    match &e.kind {
        k if k.is_block_like() => true,
        ExprKind::Binary { lhs, .. } => starts_with_block_like(lhs),
        ExprKind::Index { base, .. } => starts_with_block_like(base),
        _ => false,
    }
}

impl Printer {
    fn pretty(&self) -> bool {
        self.style == Style::Pretty
    }

    fn sp(&mut self) {
        if self.pretty() {
            self.out.push(' ');
        }
    }

    fn newline(&mut self) {
        if self.pretty() {
            self.out.push('\n');
            for _ in 0..self.indent {
                self.out.push_str("    ");
            }
        }
    }

    fn function(&mut self, f: &Function) {
        self.out.push_str("fn ");
        self.out.push_str(&f.name.name);
        self.out.push('(');
        for (i, p) in f.params.iter().enumerate() {
            if i > 0 {
                self.out.push(',');
                self.sp();
            }
            self.out.push_str(&p.name.name);
            self.out.push(':');
            self.sp();
            self.ty(&p.ty);
        }
        self.out.push(')');
        if let Some(r) = &f.ret {
            self.sp();
            self.out.push_str("->");
            self.sp();
            self.ty(r);
        }
        self.sp();
        self.block(&f.body);
    }

    fn ty(&mut self, t: &TypeExpr) {
        match t {
            TypeExpr::Named(i) => self.out.push_str(&i.name),
            TypeExpr::Array { elem, len, .. } => {
                self.out.push('[');
                self.ty(elem);
                self.out.push(';');
                self.sp();
                self.out.push_str(&len.to_string());
                self.out.push(']');
            }
        }
    }

    fn block(&mut self, b: &Block) {
        self.out.push('{');
        if b.stmts.is_empty() && b.tail.is_none() {
            self.out.push('}');
            return;
        }
        self.indent += 1;
        for s in &b.stmts {
            self.newline();
            self.stmt(s);
        }
        if let Some(t) = &b.tail {
            self.newline();
            self.stmt_start_expr(t);
        }
        self.indent -= 1;
        self.newline();
        self.out.push('}');
    }

    fn stmt_start_expr(&mut self, e: &Expr) {
        if !e.kind.is_block_like() && starts_with_block_like(e) {
            self.out.push('(');
            self.expr(e);
            self.out.push(')');
        } else {
            self.expr(e);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let {
                mutable,
                name,
                ty,
                init,
                ..
            } => {
                self.out.push_str(if *mutable { "var " } else { "let " });
                self.out.push_str(&name.name);
                if let Some(t) = ty {
                    self.out.push(':');
                    self.sp();
                    self.ty(t);
                }
                self.sp();
                self.out.push('=');
                self.sp();
                self.expr(init);
                self.out.push(';');
            }
            Stmt::Assign { target, value, .. } => {
                self.stmt_start_expr(target);
                self.sp();
                self.out.push('=');
                self.sp();
                self.expr(value);
                self.out.push(';');
            }
            Stmt::Expr { expr, semi, .. } => {
                self.stmt_start_expr(expr);
                if *semi {
                    self.out.push(';');
                }
            }
        }
    }

    fn operand(&mut self, e: &Expr, parent: OpGroup, side: Side) {
        if needs_parens(e, parent, side) {
            self.out.push('(');
            self.expr(e);
            self.out.push(')');
        } else {
            self.expr(e);
        }
    }

    fn range_bound(&mut self, e: &Expr) {
        let wrap = match &e.kind {
            ExprKind::Binary { op, .. } => tier(op.group()) < 2,
            ExprKind::Return(_) => true,
            _ => false,
        };
        if wrap {
            self.out.push('(');
        }
        self.expr(e);
        if wrap {
            self.out.push(')');
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Int(v) => self.out.push_str(&v.to_string()),
            ExprKind::Float(t) => self.out.push_str(t),
            ExprKind::Bool(b) => self.out.push_str(if *b { "true" } else { "false" }),
            ExprKind::Name(n) => self.out.push_str(n),
            ExprKind::Unary { op, operand } => {
                self.out.push(match op {
                    UnaryOp::Neg => '-',
                    UnaryOp::Not => '!',
                });
                let wrap = matches!(operand.kind, ExprKind::Binary { .. } | ExprKind::Return(_));
                if wrap {
                    self.out.push('(');
                }
                self.expr(operand);
                if wrap {
                    self.out.push(')');
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let g = op.group();
                self.operand(lhs, g, Side::Left);
                self.sp();
                self.out.push_str(op.symbol());
                self.sp();
                self.operand(rhs, g, Side::Right);
            }
            ExprKind::Call { callee, args } => {
                self.out.push_str(&callee.name);
                self.out.push('(');
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        self.out.push(',');
                        self.sp();
                    }
                    self.expr(a);
                }
                self.out.push(')');
            }
            ExprKind::Index { base, index } => {
                let wrap = !matches!(
                    base.kind,
                    ExprKind::Name(_)
                        | ExprKind::Call { .. }
                        | ExprKind::Index { .. }
                        | ExprKind::ArrayList(_)
                        | ExprKind::ArrayRepeat { .. }
                );
                if wrap {
                    self.out.push('(');
                }
                self.expr(base);
                if wrap {
                    self.out.push(')');
                }
                self.out.push('[');
                self.expr(index);
                self.out.push(']');
            }
            ExprKind::ArrayList(items) => {
                self.out.push('[');
                for (i, a) in items.iter().enumerate() {
                    if i > 0 {
                        self.out.push(',');
                        self.sp();
                    }
                    self.expr(a);
                }
                self.out.push(']');
            }
            ExprKind::ArrayRepeat { value, len } => {
                self.out.push('[');
                self.expr(value);
                self.out.push(';');
                self.sp();
                self.out.push_str(&len.to_string());
                self.out.push(']');
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::If { cond, then, els } => {
                self.out.push_str("if ");
                self.expr(cond);
                self.sp();
                self.block(then);
                if let Some(e) = els {
                    self.sp();
                    self.out.push_str("else");
                    match &e.kind {
                        ExprKind::Block(b) => {
                            self.sp();
                            self.block(b);
                        }
                        _ => {
                            self.out.push(' ');
                            self.expr(e);
                        }
                    }
                }
            }
            ExprKind::While { cond, body } => {
                self.out.push_str("while ");
                self.expr(cond);
                self.sp();
                self.block(body);
            }
            ExprKind::For {
                var,
                start,
                end,
                body,
            } => {
                self.out.push_str("for ");
                self.out.push_str(&var.name);
                self.out.push_str(" in ");
                // Range bounds are parsed at the arithmetic tier.
                self.range_bound(start);
                self.out.push_str("..");
                self.range_bound(end);
                self.sp();
                self.block(body);
            }
            ExprKind::Return(v) => {
                self.out.push_str("return");
                if let Some(v) = v {
                    self.out.push(' ');
                    self.expr(v);
                }
            }
            ExprKind::Break => self.out.push_str("break"),
            ExprKind::Continue => self.out.push_str("continue"),
        }
    }
}
