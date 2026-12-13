//! Deterministic lexer. The token set and rules are specified in
//! SPECIFICATION.md, section "Lexical structure".

use tamp_diagnostics::{Diagnostic, Phase, Span, codes};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Ident,
    Int,
    Float,
    // Keywords.
    Fn,
    Let,
    Var,
    If,
    Else,
    While,
    For,
    In,
    Return,
    Break,
    Continue,
    True,
    False,
    // Punctuation.
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Colon,
    Arrow,
    DotDot,
    Eq,
    // Operators.
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusWrap,
    MinusWrap,
    StarWrap,
    Amp,
    Pipe,
    Caret,
    Shl,
    Shr,
    Bang,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Eof,
}

impl TokenKind {
    /// Human-readable description used in diagnostics.
    pub fn describe(self) -> &'static str {
        use TokenKind::*;
        match self {
            Ident => "identifier",
            Int => "integer literal",
            Float => "float literal",
            Fn => "`fn`",
            Let => "`let`",
            Var => "`var`",
            If => "`if`",
            Else => "`else`",
            While => "`while`",
            For => "`for`",
            In => "`in`",
            Return => "`return`",
            Break => "`break`",
            Continue => "`continue`",
            True => "`true`",
            False => "`false`",
            LParen => "`(`",
            RParen => "`)`",
            LBrace => "`{`",
            RBrace => "`}`",
            LBracket => "`[`",
            RBracket => "`]`",
            Comma => "`,`",
            Semi => "`;`",
            Colon => "`:`",
            Arrow => "`->`",
            DotDot => "`..`",
            Eq => "`=`",
            Plus => "`+`",
            Minus => "`-`",
            Star => "`*`",
            Slash => "`/`",
            Percent => "`%`",
            PlusWrap => "`+%`",
            MinusWrap => "`-%`",
            StarWrap => "`*%`",
            Amp => "`&`",
            Pipe => "`|`",
            Caret => "`^`",
            Shl => "`<<`",
            Shr => "`>>`",
            Bang => "`!`",
            EqEq => "`==`",
            Ne => "`!=`",
            Lt => "`<`",
            Le => "`<=`",
            Gt => "`>`",
            Ge => "`>=`",
            AndAnd => "`&&`",
            OrOr => "`||`",
            Eof => "end of input",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

fn keyword(word: &str) -> Option<TokenKind> {
    use TokenKind::*;
    Some(match word {
        "fn" => Fn,
        "let" => Let,
        "var" => Var,
        "if" => If,
        "else" => Else,
        "while" => While,
        "for" => For,
        "in" => In,
        "return" => Return,
        "break" => Break,
        "continue" => Continue,
        "true" => True,
        "false" => False,
        _ => return None,
    })
}

/// Splits `src` into tokens. Always ends with an `Eof` token. Lexing continues
/// after an error so that several lexical errors can be reported at once;
/// offending bytes are skipped.
pub fn lex(src: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let bytes = src.as_bytes();
    let mut tokens = Vec::new();
    let mut diags = Vec::new();
    let mut i = 0usize;
    let span = |a: usize, b: usize| Span::new(a as u32, b as u32);

    while i < bytes.len() {
        let c = bytes[i];
        let start = i;
        match c {
            b' ' | b'\t' | b'\n' | b'\r' => {
                i += 1;
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                // Comments may contain any UTF-8 text.
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let kind = keyword(&src[start..i]).unwrap_or(TokenKind::Ident);
                tokens.push(Token {
                    kind,
                    span: span(start, i),
                });
                continue;
            }
            b'0'..=b'9' => {
                let (kind, end, diag) = lex_number(bytes, start);
                if let Some(d) = diag {
                    diags.push(d);
                }
                tokens.push(Token {
                    kind,
                    span: span(start, end),
                });
                i = end;
                continue;
            }
            _ => {}
        }

        let next = bytes.get(i + 1).copied();
        use TokenKind::*;
        let (kind, len) = match (c, next) {
            (b'-', Some(b'>')) => (Arrow, 2),
            (b'.', Some(b'.')) => (DotDot, 2),
            (b'+', Some(b'%')) => (PlusWrap, 2),
            (b'-', Some(b'%')) => (MinusWrap, 2),
            (b'*', Some(b'%')) => (StarWrap, 2),
            (b'<', Some(b'<')) => (Shl, 2),
            (b'>', Some(b'>')) => (Shr, 2),
            (b'=', Some(b'=')) => (EqEq, 2),
            (b'!', Some(b'=')) => (Ne, 2),
            (b'<', Some(b'=')) => (Le, 2),
            (b'>', Some(b'=')) => (Ge, 2),
            (b'&', Some(b'&')) => (AndAnd, 2),
            (b'|', Some(b'|')) => (OrOr, 2),
            (b'(', _) => (LParen, 1),
            (b')', _) => (RParen, 1),
            (b'{', _) => (LBrace, 1),
            (b'}', _) => (RBrace, 1),
            (b'[', _) => (LBracket, 1),
            (b']', _) => (RBracket, 1),
            (b',', _) => (Comma, 1),
            (b';', _) => (Semi, 1),
            (b':', _) => (Colon, 1),
            (b'=', _) => (Eq, 1),
            (b'+', _) => (Plus, 1),
            (b'-', _) => (Minus, 1),
            (b'*', _) => (Star, 1),
            (b'/', _) => (Slash, 1),
            (b'%', _) => (Percent, 1),
            (b'&', _) => (Amp, 1),
            (b'|', _) => (Pipe, 1),
            (b'^', _) => (Caret, 1),
            (b'!', _) => (Bang, 1),
            (b'<', _) => (Lt, 1),
            (b'>', _) => (Gt, 1),
            _ => {
                if c.is_ascii() {
                    diags.push(
                        Diagnostic::error(
                            codes::INVALID_CHARACTER,
                            Phase::Lex,
                            format!("unexpected character {:?}", c as char),
                        )
                        .with_span(span(i, i + 1)),
                    );
                    i += 1;
                } else {
                    let ch = src[i..].chars().next().expect("non-empty");
                    let w = ch.len_utf8();
                    diags.push(
                        Diagnostic::error(
                            codes::NON_ASCII,
                            Phase::Lex,
                            format!("non-ASCII character {ch:?} outside a comment"),
                        )
                        .with_span(span(i, i + w)),
                    );
                    i += w;
                }
                continue;
            }
        };
        tokens.push(Token {
            kind,
            span: span(i, i + len),
        });
        i += len;
    }
    tokens.push(Token {
        kind: TokenKind::Eof,
        span: span(bytes.len(), bytes.len()),
    });
    (tokens, diags)
}

fn lex_number(bytes: &[u8], start: usize) -> (TokenKind, usize, Option<Diagnostic>) {
    let span = |a: usize, b: usize| Span::new(a as u32, b as u32);
    let mut i = start;
    let is_ident_char = |b: u8| b.is_ascii_alphanumeric() || b == b'_';

    if bytes[i] == b'0' && matches!(bytes.get(i + 1), Some(b'x')) {
        i += 2;
        let digits = i;
        while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
            i += 1;
        }
        let bad_tail = i < bytes.len() && is_ident_char(bytes[i]);
        while i < bytes.len() && is_ident_char(bytes[i]) {
            i += 1;
        }
        if i == digits || bad_tail {
            let d = Diagnostic::error(
                codes::MALFORMED_NUMBER,
                Phase::Lex,
                "malformed hexadecimal literal",
            )
            .with_span(span(start, i))
            .with_note("hexadecimal literals are `0x` followed by one or more of 0-9, a-f, A-F");
            return (TokenKind::Int, i, Some(d));
        }
        return (TokenKind::Int, i, None);
    }

    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let int_end = i;
    let mut kind = TokenKind::Int;
    // A '.' starts a fraction only when a digit follows, so `0..n` lexes as
    // `0`, `..`, `n`.
    if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(|b| b.is_ascii_digit()) {
        kind = TokenKind::Float;
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if matches!(bytes.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(bytes.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if bytes.get(j).is_some_and(|b| b.is_ascii_digit()) {
                i = j;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
        }
    }
    if i < bytes.len() && is_ident_char(bytes[i]) {
        while i < bytes.len() && is_ident_char(bytes[i]) {
            i += 1;
        }
        let d = Diagnostic::error(codes::MALFORMED_NUMBER, Phase::Lex, "malformed number literal")
            .with_span(span(start, i))
            .with_note("literals have no type suffix; the type comes from context or an explicit conversion such as `u8(5)`");
        return (kind, i, Some(d));
    }
    if int_end - start > 1 && bytes[start] == b'0' {
        let d = Diagnostic::error(
            codes::LEADING_ZERO,
            Phase::Lex,
            "decimal literal with a leading zero",
        )
        .with_span(span(start, int_end))
        .with_note("leading zeros are rejected so that no literal can be mistaken for octal");
        return (kind, i, Some(d));
    }
    (kind, i, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        let (t, d) = lex(src);
        assert!(d.is_empty(), "{d:?}");
        t.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn keywords_and_identifiers() {
        assert_eq!(kinds("fn f let x var"), vec![Fn, Ident, Let, Ident, Var, Eof]);
        assert_eq!(kinds("fnx _a1"), vec![Ident, Ident, Eof]);
    }

    #[test]
    fn range_is_not_a_float() {
        assert_eq!(kinds("0..n"), vec![Int, DotDot, Ident, Eof]);
        assert_eq!(kinds("1.5"), vec![Float, Eof]);
        assert_eq!(kinds("1.5e-3"), vec![Float, Eof]);
    }

    #[test]
    fn two_char_operators() {
        assert_eq!(
            kinds("a+%b-%c*%d->e<<f>>g==h!=i<=j>=k&&l||m"),
            vec![
                Ident, PlusWrap, Ident, MinusWrap, Ident, StarWrap, Ident, Arrow, Ident, Shl, Ident, Shr,
                Ident, EqEq, Ident, Ne, Ident, Le, Ident, Ge, Ident, AndAnd, Ident, OrOr, Ident, Eof
            ]
        );
    }

    #[test]
    fn comments_may_hold_unicode() {
        assert_eq!(kinds("x // h\u{e9}llo\ny"), vec![Ident, Ident, Eof]);
    }

    #[test]
    fn rejects_bad_input() {
        let (_, d) = lex("a \u{e9} $ 012 0x 5u8");
        let codes: Vec<_> = d.iter().map(|d| d.code).collect();
        assert_eq!(
            codes,
            vec![
                codes::NON_ASCII,
                codes::INVALID_CHARACTER,
                codes::LEADING_ZERO,
                codes::MALFORMED_NUMBER,
                codes::MALFORMED_NUMBER
            ]
        );
    }
}
