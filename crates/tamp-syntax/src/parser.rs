//! Recursive-descent parser. The grammar is LL(1) except for assignment,
//! which is recognised after parsing the left-hand expression.
//!
//! Expressions use three tiers (logical < comparison < arithmetic). Inside a
//! tier, operators from different groups may not be mixed without
//! parentheses, comparisons do not chain, and `&&`/`||` do not mix. These
//! rules remove operator precedence as a source of ambiguity.

use crate::ast::*;
use crate::lexer::{Token, TokenKind};
use tamp_diagnostics::{Diagnostic, Edit, Phase, Span, codes};

/// Maximum nesting of expressions and blocks. Deeper input is rejected with
/// `TAMP-E0205` instead of risking stack exhaustion in later passes.
pub const MAX_NESTING: u32 = 128;

#[derive(Debug)]
struct Fatal;

type PResult<T> = Result<T, Fatal>;

struct Parser<'a> {
    src: &'a str,
    tokens: &'a [Token],
    pos: usize,
    depth: u32,
    next_id: u32,
    diags: Vec<Diagnostic>,
}

/// Parses a token stream. Returns the functions that parsed without error and
/// all diagnostics. After an error, parsing resumes at the next top-level
/// `fn`, so each function reports at most one syntax error.
pub fn parse(src: &str, tokens: &[Token]) -> (Program, Vec<Diagnostic>) {
    let mut p = Parser {
        src,
        tokens,
        pos: 0,
        depth: 0,
        next_id: 0,
        diags: Vec::new(),
    };
    let mut functions = Vec::new();
    while p.peek() != TokenKind::Eof {
        if p.peek() != TokenKind::Fn {
            p.error_here("expected `fn`");
            p.recover_to_item();
            continue;
        }
        match p.function() {
            Ok(f) => functions.push(f),
            Err(Fatal) => p.recover_to_item(),
        }
    }
    (Program { functions }, p.diags)
}

impl<'a> Parser<'a> {
    fn peek(&self) -> TokenKind {
        self.tokens[self.pos].kind
    }

    fn span(&self) -> Span {
        self.tokens[self.pos].span
    }

    fn bump(&mut self) -> Token {
        let t = self.tokens[self.pos];
        if t.kind != TokenKind::Eof {
            self.pos += 1;
        }
        t
    }

    fn eat(&mut self, kind: TokenKind) -> bool {
        if self.peek() == kind {
            self.bump();
            true
        } else {
            false
        }
    }

    fn error_here(&mut self, expected: &str) {
        let t = self.tokens[self.pos];
        self.diags.push(
            Diagnostic::error(
                codes::UNEXPECTED_TOKEN,
                Phase::Parse,
                format!("{expected}, found {}", t.kind.describe()),
            )
            .with_span(t.span),
        );
    }

    fn expect(&mut self, kind: TokenKind) -> PResult<Token> {
        if self.peek() == kind {
            Ok(self.bump())
        } else {
            self.error_here(&format!("expected {}", kind.describe()));
            Err(Fatal)
        }
    }

    fn recover_to_item(&mut self) {
        // Skip at least one token, then stop at a `fn` at brace depth zero.
        let mut depth = 0i32;
        self.bump();
        loop {
            match self.peek() {
                TokenKind::Eof => return,
                TokenKind::Fn if depth <= 0 => return,
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => depth -= 1,
                _ => {}
            }
            self.bump();
        }
    }

    fn enter(&mut self) -> PResult<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            self.diags.push(
                Diagnostic::error(
                    codes::NESTING_TOO_DEEP,
                    Phase::Parse,
                    format!("nesting exceeds the limit of {MAX_NESTING}"),
                )
                .with_span(self.span()),
            );
            return Err(Fatal);
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn node(&mut self, kind: ExprKind, span: Span) -> Expr {
        let id = NodeId(self.next_id);
        self.next_id += 1;
        Expr { id, kind, span }
    }

    fn ident(&mut self) -> PResult<Ident> {
        let t = self.expect(TokenKind::Ident)?;
        Ok(Ident {
            name: self.text(t.span).to_string(),
            span: t.span,
        })
    }

    fn text(&self, span: Span) -> &'a str {
        &self.src[span.start as usize..span.end as usize]
    }

    fn function(&mut self) -> PResult<Function> {
        let start = self.expect(TokenKind::Fn)?.span;
        let name = self.ident()?;
        self.expect(TokenKind::LParen)?;
        let mut params = Vec::new();
        if self.peek() != TokenKind::RParen {
            loop {
                let pname = self.ident()?;
                self.expect(TokenKind::Colon)?;
                let ty = self.type_expr()?;
                params.push(Param { name: pname, ty });
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen)?;
        let ret = if self.eat(TokenKind::Arrow) {
            Some(self.type_expr()?)
        } else {
            None
        };
        let body = self.block()?;
        let span = start.to(body.span);
        Ok(Function {
            name,
            params,
            ret,
            body,
            span,
        })
    }

    fn type_expr(&mut self) -> PResult<TypeExpr> {
        if self.peek() == TokenKind::LBracket {
            self.enter()?;
            let start = self.bump().span;
            let elem = self.type_expr()?;
            self.expect(TokenKind::Semi)?;
            let len = self.int_literal()?;
            let end = self.expect(TokenKind::RBracket)?.span;
            self.leave();
            Ok(TypeExpr::Array {
                elem: Box::new(elem),
                len,
                span: start.to(end),
            })
        } else {
            Ok(TypeExpr::Named(self.ident()?))
        }
    }

    fn int_literal(&mut self) -> PResult<u64> {
        let t = self.expect(TokenKind::Int)?;
        Ok(self.int_value(t.span))
    }

    /// Value of an integer literal token. Literals above `u64::MAX` are
    /// reported and replaced with 0 so that parsing can continue.
    fn int_value(&mut self, span: Span) -> u64 {
        let text = self.text(span);
        let parsed = if let Some(hex) = text.strip_prefix("0x") {
            u64::from_str_radix(hex, 16)
        } else {
            text.parse::<u64>()
        };
        match parsed {
            Ok(v) => v,
            Err(_) => {
                // Malformed literals were already reported by the lexer.
                let well_formed = match text.strip_prefix("0x") {
                    Some(h) => !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()),
                    None => text.bytes().all(|b| b.is_ascii_digit()),
                };
                if well_formed {
                    self.diags.push(
                        Diagnostic::error(
                            codes::LITERAL_TOO_LARGE,
                            Phase::Parse,
                            "integer literal exceeds the largest 64-bit value",
                        )
                        .with_span(span),
                    );
                }
                0
            }
        }
    }

    fn block(&mut self) -> PResult<Block> {
        self.enter()?;
        let start = self.expect(TokenKind::LBrace)?.span;
        let mut stmts = Vec::new();
        let mut tail = None;
        loop {
            match self.peek() {
                TokenKind::RBrace => break,
                TokenKind::Let | TokenKind::Var => {
                    stmts.push(self.let_stmt()?);
                    continue;
                }
                _ => {}
            }
            let expr = if self.starts_block_like() {
                self.block_like()?
            } else {
                self.expr()?
            };
            match self.peek() {
                TokenKind::Eq if !expr.kind.is_block_like() => {
                    self.bump();
                    if !matches!(expr.kind, ExprKind::Name(_) | ExprKind::Index { .. }) {
                        self.diags.push(
                            Diagnostic::error(
                                codes::INVALID_ASSIGN_TARGET,
                                Phase::Parse,
                                "left side of `=` must be a variable or an indexed element",
                            )
                            .with_span(expr.span),
                        );
                        return Err(Fatal);
                    }
                    let value = self.expr()?;
                    let end = self.expect(TokenKind::Semi)?.span;
                    let span = expr.span.to(end);
                    stmts.push(Stmt::Assign {
                        target: expr,
                        value,
                        span,
                    });
                }
                TokenKind::Semi => {
                    let end = self.bump().span;
                    let span = expr.span.to(end);
                    stmts.push(Stmt::Expr {
                        expr,
                        semi: true,
                        span,
                    });
                }
                TokenKind::RBrace => {
                    tail = Some(Box::new(expr));
                    break;
                }
                _ if expr.kind.is_block_like() => {
                    let span = expr.span;
                    stmts.push(Stmt::Expr {
                        expr,
                        semi: false,
                        span,
                    });
                }
                _ => {
                    let t = self.tokens[self.pos];
                    self.diags.push(
                        Diagnostic::error(
                            codes::MISSING_SEMICOLON,
                            Phase::Parse,
                            format!(
                                "expected `;` or `}}` after expression, found {}",
                                t.kind.describe()
                            ),
                        )
                        .with_span(t.span)
                        .with_suggestion(
                            "end the statement with `;`",
                            vec![Edit {
                                span: Span::new(expr.span.end, expr.span.end),
                                text: ";".into(),
                            }],
                        ),
                    );
                    return Err(Fatal);
                }
            }
        }
        let end = self.expect(TokenKind::RBrace)?.span;
        self.leave();
        Ok(Block {
            stmts,
            tail,
            span: start.to(end),
        })
    }

    fn let_stmt(&mut self) -> PResult<Stmt> {
        let kw = self.bump();
        let mutable = kw.kind == TokenKind::Var;
        let name = self.ident()?;
        let ty = if self.eat(TokenKind::Colon) {
            Some(self.type_expr()?)
        } else {
            None
        };
        self.expect(TokenKind::Eq)?;
        let init = self.expr()?;
        let end = self.expect(TokenKind::Semi)?.span;
        Ok(Stmt::Let {
            mutable,
            name,
            ty,
            init,
            span: kw.span.to(end),
        })
    }

    fn starts_block_like(&self) -> bool {
        matches!(
            self.peek(),
            TokenKind::If | TokenKind::While | TokenKind::For | TokenKind::LBrace
        )
    }

    fn block_like(&mut self) -> PResult<Expr> {
        match self.peek() {
            TokenKind::If => self.if_expr(),
            TokenKind::While => {
                self.enter()?;
                let start = self.bump().span;
                let cond = self.expr()?;
                let body = self.block()?;
                self.leave();
                let span = start.to(body.span);
                Ok(self.node(
                    ExprKind::While {
                        cond: Box::new(cond),
                        body,
                    },
                    span,
                ))
            }
            TokenKind::For => {
                self.enter()?;
                let start = self.bump().span;
                let var = self.ident()?;
                self.expect(TokenKind::In)?;
                let lo = self.arith()?;
                self.expect(TokenKind::DotDot)?;
                let hi = self.arith()?;
                let body = self.block()?;
                self.leave();
                let span = start.to(body.span);
                Ok(self.node(
                    ExprKind::For {
                        var,
                        start: Box::new(lo),
                        end: Box::new(hi),
                        body,
                    },
                    span,
                ))
            }
            _ => {
                let b = self.block()?;
                let span = b.span;
                Ok(self.node(ExprKind::Block(b), span))
            }
        }
    }

    fn if_expr(&mut self) -> PResult<Expr> {
        self.enter()?;
        let start = self.expect(TokenKind::If)?.span;
        let cond = self.expr()?;
        let then = self.block()?;
        let mut span = start.to(then.span);
        let els = if self.eat(TokenKind::Else) {
            let e = if self.peek() == TokenKind::If {
                self.if_expr()?
            } else {
                let b = self.block()?;
                let s = b.span;
                self.node(ExprKind::Block(b), s)
            };
            span = span.to(e.span);
            Some(Box::new(e))
        } else {
            None
        };
        self.leave();
        Ok(self.node(
            ExprKind::If {
                cond: Box::new(cond),
                then,
                els,
            },
            span,
        ))
    }

    pub(crate) fn expr(&mut self) -> PResult<Expr> {
        self.enter()?;
        let e = self.logical();
        self.leave();
        e
    }

    fn logical(&mut self) -> PResult<Expr> {
        let mut lhs = self.comparison()?;
        let op = match self.peek() {
            TokenKind::AndAnd => BinaryOp::And,
            TokenKind::OrOr => BinaryOp::Or,
            _ => return Ok(lhs),
        };
        let op_tok = op_token(op);
        let mut last = lhs.span;
        while self.peek() == op_tok {
            self.bump();
            let rhs = self.comparison()?;
            last = rhs.span;
            let span = lhs.span.to(rhs.span);
            lhs = self.node(
                ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            );
        }
        if matches!(self.peek(), TokenKind::AndAnd | TokenKind::OrOr) {
            self.bump();
            let rhs = self.comparison()?;
            self.diags.push(grouping_error(
                codes::MIXED_LOGICAL,
                "`&&` and `||` cannot be mixed without parentheses",
                lhs.span,
                last,
                rhs.span,
            ));
            return Err(Fatal);
        }
        Ok(lhs)
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let lhs = self.arith()?;
        let Some(op) = comparison_op(self.peek()) else {
            return Ok(lhs);
        };
        self.bump();
        let rhs = self.arith()?;
        let span = lhs.span.to(rhs.span);
        let e = self.node(
            ExprKind::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            span,
        );
        if comparison_op(self.peek()).is_some() {
            let t = self.tokens[self.pos];
            self.diags.push(
                Diagnostic::error(
                    codes::CHAINED_COMPARISON,
                    Phase::Parse,
                    "comparison operators cannot be chained",
                )
                .with_span(t.span)
                .with_note("write `a<b&&b<c` to test both conditions"),
            );
            return Err(Fatal);
        }
        Ok(e)
    }

    fn arith(&mut self) -> PResult<Expr> {
        let first = self.unary()?;
        let Some(op) = arith_op(self.peek()) else {
            return Ok(first);
        };
        match op.group() {
            OpGroup::Additive | OpGroup::Multiplicative => self.sum(first),
            group => self.bit_chain(first, group),
        }
    }

    /// `a+b*c-d`: multiplicative operators bind tighter than additive ones,
    /// and each level is left-associative. An operator of another group
    /// after the sum is a grouping error.
    fn sum(&mut self, first: Expr) -> PResult<Expr> {
        let (mut lhs, mut last) = self.term(first)?;
        let mut group = OpGroup::Multiplicative;
        while let Some(op) = arith_op(self.peek()).filter(|o| o.group() == OpGroup::Additive) {
            self.bump();
            let operand = self.unary()?;
            let (rhs, rhs_last) = self.term(operand)?;
            last = rhs_last;
            group = OpGroup::Additive;
            lhs = self.binary(op, lhs, rhs);
        }
        self.reject_mixed(&lhs, group, last)?;
        Ok(lhs)
    }

    /// The multiplicative chain that starts with `first`, and the span of
    /// its last operand.
    fn term(&mut self, first: Expr) -> PResult<(Expr, Span)> {
        let mut last = first.span;
        let mut lhs = first;
        while let Some(op) = arith_op(self.peek()).filter(|o| o.group() == OpGroup::Multiplicative) {
            self.bump();
            let rhs = self.unary()?;
            last = rhs.span;
            lhs = self.binary(op, lhs, rhs);
        }
        Ok((lhs, last))
    }

    /// A chain of one bit or shift group, such as `a&b&c` or `a<<b>>c`.
    /// Any other arithmetic operator after it is a grouping error.
    fn bit_chain(&mut self, first: Expr, group: OpGroup) -> PResult<Expr> {
        let mut last = first.span;
        let mut lhs = first;
        while let Some(op) = arith_op(self.peek()).filter(|o| o.group() == group) {
            self.bump();
            let rhs = self.unary()?;
            last = rhs.span;
            lhs = self.binary(op, lhs, rhs);
        }
        self.reject_mixed(&lhs, group, last)?;
        Ok(lhs)
    }

    /// Reports `TAMP-E0202` if an arithmetic operator follows `chain`, a
    /// chain of `group` whose last operand spans `last`.
    fn reject_mixed(&mut self, chain: &Expr, group: OpGroup, last: Span) -> PResult<()> {
        let Some(op) = arith_op(self.peek()) else {
            return Ok(());
        };
        self.bump();
        let rhs = self.unary()?;
        self.diags.push(grouping_error(
            codes::MIXED_OPERATORS,
            &format!(
                "`{}` cannot follow a `{}` chain without parentheses",
                op.symbol(),
                group_example(group)
            ),
            chain.span,
            last,
            rhs.span,
        ));
        Err(Fatal)
    }

    fn binary(&mut self, op: BinaryOp, lhs: Expr, rhs: Expr) -> Expr {
        let span = lhs.span.to(rhs.span);
        self.node(
            ExprKind::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            span,
        )
    }

    fn unary(&mut self) -> PResult<Expr> {
        let op = match self.peek() {
            TokenKind::Minus => UnaryOp::Neg,
            TokenKind::Bang => UnaryOp::Not,
            _ => return self.postfix(),
        };
        self.enter()?;
        let start = self.bump().span;
        let operand = self.unary()?;
        self.leave();
        let span = start.to(operand.span);
        Ok(self.node(
            ExprKind::Unary {
                op,
                operand: Box::new(operand),
            },
            span,
        ))
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        while self.peek() == TokenKind::LBracket {
            self.enter()?;
            self.bump();
            let index = self.expr()?;
            let end = self.expect(TokenKind::RBracket)?.span;
            self.leave();
            let span = e.span.to(end);
            e = self.node(
                ExprKind::Index {
                    base: Box::new(e),
                    index: Box::new(index),
                },
                span,
            );
        }
        Ok(e)
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.tokens[self.pos];
        match t.kind {
            TokenKind::Int => {
                self.bump();
                let v = self.int_value(t.span);
                Ok(self.node(ExprKind::Int(v), t.span))
            }
            TokenKind::Float => {
                self.bump();
                let text = self.text(t.span).to_string();
                Ok(self.node(ExprKind::Float(text), t.span))
            }
            TokenKind::True | TokenKind::False => {
                self.bump();
                Ok(self.node(ExprKind::Bool(t.kind == TokenKind::True), t.span))
            }
            TokenKind::Ident => {
                let name = self.ident()?;
                if self.peek() != TokenKind::LParen {
                    let span = name.span;
                    return Ok(self.node(ExprKind::Name(name.name), span));
                }
                self.bump();
                let mut args = Vec::new();
                if self.peek() != TokenKind::RParen {
                    loop {
                        args.push(self.expr()?);
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                    }
                }
                let end = self.expect(TokenKind::RParen)?.span;
                let span = name.span.to(end);
                Ok(self.node(ExprKind::Call { callee: name, args }, span))
            }
            TokenKind::LParen => {
                self.bump();
                let mut e = self.expr()?;
                let end = self.expect(TokenKind::RParen)?.span;
                // Parentheses only group; the span is widened so diagnostics
                // cover them.
                e.span = t.span.to(end);
                Ok(e)
            }
            TokenKind::LBracket => {
                self.enter()?;
                self.bump();
                let first = self.expr()?;
                let kind = if self.eat(TokenKind::Semi) {
                    let len = self.int_literal()?;
                    ExprKind::ArrayRepeat {
                        value: Box::new(first),
                        len,
                    }
                } else {
                    let mut items = vec![first];
                    while self.eat(TokenKind::Comma) {
                        items.push(self.expr()?);
                    }
                    ExprKind::ArrayList(items)
                };
                let end = self.expect(TokenKind::RBracket)?.span;
                self.leave();
                Ok(self.node(kind, t.span.to(end)))
            }
            TokenKind::If | TokenKind::While | TokenKind::For | TokenKind::LBrace => self.block_like(),
            TokenKind::Return => {
                self.bump();
                let value = if matches!(self.peek(), TokenKind::Semi | TokenKind::RBrace) {
                    None
                } else {
                    Some(Box::new(self.expr()?))
                };
                let span = value.as_ref().map_or(t.span, |v| t.span.to(v.span));
                Ok(self.node(ExprKind::Return(value), span))
            }
            TokenKind::Break => {
                self.bump();
                Ok(self.node(ExprKind::Break, t.span))
            }
            TokenKind::Continue => {
                self.bump();
                Ok(self.node(ExprKind::Continue, t.span))
            }
            _ => {
                self.error_here("expected an expression");
                Err(Fatal)
            }
        }
    }
}

fn op_token(op: BinaryOp) -> TokenKind {
    match op {
        BinaryOp::And => TokenKind::AndAnd,
        BinaryOp::Or => TokenKind::OrOr,
        _ => unreachable!("only logical operators are looked up"),
    }
}

fn comparison_op(t: TokenKind) -> Option<BinaryOp> {
    Some(match t {
        TokenKind::EqEq => BinaryOp::Eq,
        TokenKind::Ne => BinaryOp::Ne,
        TokenKind::Lt => BinaryOp::Lt,
        TokenKind::Le => BinaryOp::Le,
        TokenKind::Gt => BinaryOp::Gt,
        TokenKind::Ge => BinaryOp::Ge,
        _ => return None,
    })
}

fn arith_op(t: TokenKind) -> Option<BinaryOp> {
    Some(match t {
        TokenKind::Plus => BinaryOp::Add,
        TokenKind::Minus => BinaryOp::Sub,
        TokenKind::Star => BinaryOp::Mul,
        TokenKind::Slash => BinaryOp::Div,
        TokenKind::Percent => BinaryOp::Rem,
        TokenKind::PlusWrap => BinaryOp::AddWrap,
        TokenKind::MinusWrap => BinaryOp::SubWrap,
        TokenKind::StarWrap => BinaryOp::MulWrap,
        TokenKind::Amp => BinaryOp::BitAnd,
        TokenKind::Pipe => BinaryOp::BitOr,
        TokenKind::Caret => BinaryOp::BitXor,
        TokenKind::Shl => BinaryOp::Shl,
        TokenKind::Shr => BinaryOp::Shr,
        _ => return None,
    })
}

fn group_example(g: OpGroup) -> &'static str {
    match g {
        OpGroup::Additive => "+/-",
        OpGroup::Multiplicative => "*,/,%",
        OpGroup::BitAnd => "&",
        OpGroup::BitOr => "|",
        OpGroup::BitXor => "^",
        OpGroup::Shift => "<</>>",
        OpGroup::Comparison => "comparison",
        OpGroup::And => "&&",
        OpGroup::Or => "||",
    }
}

/// Diagnostic for an ambiguous operator mix. `chain` covers the operand
/// chain parsed so far, `last` is its final operand and `rhs` the operand
/// after the offending operator. Both explicit groupings are offered as
/// alternative suggestions; neither is applied automatically, because
/// choosing one decides the program's meaning.
fn grouping_error(code: tamp_diagnostics::Code, msg: &str, chain: Span, last: Span, rhs: Span) -> Diagnostic {
    let ins = |at: u32, text: &str| Edit {
        span: Span::new(at, at),
        text: text.to_string(),
    };
    Diagnostic::error(code, Phase::Parse, msg)
        .with_span(chain.to(rhs))
        .with_note(
            "Tamp has no implicit precedence between operator groups; add parentheses to choose a grouping",
        )
        .with_suggestion(
            "group the left operand",
            vec![ins(chain.start, "("), ins(chain.end, ")")],
        )
        .with_suggestion(
            "group the right operand",
            vec![ins(last.start, "("), ins(rhs.end, ")")],
        )
}
