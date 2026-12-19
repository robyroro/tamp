//! Tamp surface syntax: lexer, parser, syntax tree and canonical printer.

pub mod ast;
pub mod lexer;
pub mod parser;
pub mod printer;

use tamp_diagnostics::{Diagnostic, Phase, Span, codes};

/// Largest accepted source file, in bytes.
pub const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;
/// Largest accepted token count.
pub const MAX_TOKENS: usize = 1_000_000;

/// Lexes and parses `src`. If any diagnostic is an error the returned program
/// is incomplete and must not be passed to later phases.
pub fn parse_source(src: &str) -> (ast::Program, Vec<Diagnostic>) {
    let empty = ast::Program {
        functions: Vec::new(),
    };
    if src.len() > MAX_SOURCE_BYTES {
        let d = Diagnostic::error(
            codes::SOURCE_TOO_LARGE,
            Phase::Input,
            format!("source is {} bytes; the limit is {MAX_SOURCE_BYTES}", src.len()),
        );
        return (empty, vec![d]);
    }
    let (tokens, mut diags) = lexer::lex(src);
    if tokens.len() > MAX_TOKENS {
        let d = Diagnostic::error(
            codes::TOO_MANY_TOKENS,
            Phase::Input,
            format!("source has {} tokens; the limit is {MAX_TOKENS}", tokens.len()),
        )
        .with_span(Span::new(0, 0));
        diags.push(d);
        return (empty, diags);
    }
    let (program, parse_diags) = parser::parse(src, &tokens);
    diags.extend(parse_diags);
    (program, diags)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::*;
    use crate::printer::{Style, print_program};

    fn ok(src: &str) -> Program {
        let (p, d) = parse_source(src);
        assert!(d.is_empty(), "unexpected diagnostics for {src:?}: {d:#?}");
        p
    }

    fn err_codes(src: &str) -> Vec<tamp_diagnostics::Code> {
        parse_source(src).1.into_iter().map(|d| d.code).collect()
    }

    /// Printing is a fixpoint in both styles, and pretty output parses back to
    /// the same canonical text.
    fn roundtrip(src: &str) -> String {
        let p = ok(src);
        let compact = print_program(&p, Style::Compact);
        let pretty = print_program(&p, Style::Pretty);
        assert_eq!(print_program(&ok(&compact), Style::Compact), compact);
        assert_eq!(
            print_program(&ok(&pretty), Style::Compact),
            compact,
            "pretty:\n{pretty}"
        );
        assert_eq!(print_program(&ok(&pretty), Style::Pretty), pretty);
        compact
    }

    /// The tail expression of `fn f()->i64{<expr>}` with every binary
    /// operation parenthesized, to show the tree the parser built.
    fn tree(expr: &str) -> String {
        fn paren(e: &Expr) -> String {
            match &e.kind {
                ExprKind::Binary { op, lhs, rhs } => {
                    format!("({}{}{})", paren(lhs), op.symbol(), paren(rhs))
                }
                _ => crate::printer::print_expr(e),
            }
        }
        let p = ok(&format!("fn f()->i64{{{expr}}}"));
        paren(p.functions[0].body.tail.as_ref().unwrap())
    }

    #[test]
    fn canonical_form_drops_parentheses_the_levels_make_redundant() {
        for (src, want) in [
            ("fn f()->i64{1+(2*3)}", "fn f()->i64{1+2*3}\n"),
            ("fn f()->i64{(1*2)+3}", "fn f()->i64{1*2+3}\n"),
            ("fn f()->i64{1-(2*3)}", "fn f()->i64{1-2*3}\n"),
            ("fn f()->i64{(1*2)-(3*4)}", "fn f()->i64{1*2-3*4}\n"),
            ("fn f()->i64{1+%(2*%3)}", "fn f()->i64{1+%2*%3}\n"),
            ("fn f()->i64{(1+2)*3}", "fn f()->i64{(1+2)*3}\n"),
            ("fn f()->i64{1*(2+3)}", "fn f()->i64{1*(2+3)}\n"),
            ("fn f()->i64{1-(2-3)}", "fn f()->i64{1-(2-3)}\n"),
            ("fn f()->i64{1/(2*3)}", "fn f()->i64{1/(2*3)}\n"),
            ("fn f()->i64{(1+2*3)&4}", "fn f()->i64{(1+2*3)&4}\n"),
            ("fn f()->i64{1&(2*3)}", "fn f()->i64{1&(2*3)}\n"),
            ("fn f()->i64{(1<<2)+3}", "fn f()->i64{(1<<2)+3}\n"),
        ] {
            assert_eq!(roundtrip(src), want, "{src}");
        }
    }

    #[test]
    fn multiplicative_binds_tighter_than_additive() {
        for (expr, want) in [
            ("a+b*c", "(a+(b*c))"),
            ("a*b+c", "((a*b)+c)"),
            ("a-b*c", "(a-(b*c))"),
            ("a*b-c*d", "((a*b)-(c*d))"),
            ("a+b/c", "(a+(b/c))"),
            ("a-b%c", "(a-(b%c))"),
            ("a+%b*%c", "(a+%(b*%c))"),
            ("a-b-c", "((a-b)-c)"),
            ("a*b/c", "((a*b)/c)"),
            ("a+b*c*d-e", "((a+((b*c)*d))-e)"),
            ("-a*b+c[0]*d", "((-a*b)+(c[0]*d))"),
            ("(a+b)*c", "((a+b)*c)"),
        ] {
            assert_eq!(tree(expr), want, "{expr}");
        }
    }

    #[test]
    fn other_groups_still_do_not_mix() {
        for src in [
            "fn f()->i64{1&2+3}",
            "fn f()->i64{1+2&3}",
            "fn f()->i64{1*2<<3}",
            "fn f()->i64{1+2*3&4}",
            "fn f()->i64{1<<2+3}",
            "fn f()->i64{1&2|3}",
            "fn f()->i64{1^2*3}",
        ] {
            assert_eq!(err_codes(src), vec![codes::MIXED_OPERATORS], "{src}");
        }
    }

    #[test]
    fn grouping_error_names_the_chain_it_follows() {
        let msg = |src: &str| parse_source(src).1[0].message.clone();
        assert_eq!(
            msg("fn f()->i64{1+2*3&4}"),
            "`&` cannot follow a `+/-` chain without parentheses"
        );
        assert_eq!(
            msg("fn f()->i64{1*2<<3}"),
            "`<<` cannot follow a `*,/,%` chain without parentheses"
        );
        assert_eq!(
            msg("fn f()->i64{1&2+3}"),
            "`+` cannot follow a `&` chain without parentheses"
        );
    }

    #[test]
    fn canonical_form_matches_corpus_style() {
        let src = "fn gcd(a: i64, b: i64) -> i64 {\n    var x = a;\n    var y = b;\n    while y != 0 {\n        let t = x % y;\n        x = y;\n        y = t;\n    }\n    x\n}\n";
        assert_eq!(
            roundtrip(src),
            "fn gcd(a:i64,b:i64)->i64{var x=a;var y=b;while y!=0{let t=x%y;x=y;y=t;}x}\n"
        );
    }

    #[test]
    fn roundtrips_assorted_programs() {
        for src in [
            "fn f(n:i64)->i64{if n<2{n}else{f(n-1)+f(n-2)}}",
            "fn f(a:i64,b:i64,c:i64)->i64{if a>=b&&a>=c{a}else if b>=c{b}else{c}}",
            "fn f()->i64{(1+2)*3}",
            "fn f()->i64{1+(2*3)}",
            "fn f()->i64{1-(2-3)}",
            "fn f()->i64{1-2-3}",
            "fn f()->bool{(1<2)==(3<4)}",
            "fn f()->bool{true&&(false||true)}",
            "fn f()->i64{-(-1)}",
            "fn f()->i64{--1}",
            "fn f()->i64{(if true{1}else{2})+3}",
            "fn f()->i64{var a=[1,2,3];a[0]=[0;3][1];a[2]}",
            "fn f(){for i in 0..(10*2){if i==3{continue;}if i>5{break;}}}",
            "fn f()->i64{return (1<<2)|(3&4);}",
            "fn f()->i64{{1}}",
            "fn f(){while false{}let x:[[i64;2];2]=[[1,2],[3,4]];}",
            "fn f()->u8{u8(255)+%u8(1)}",
            "fn f()->i64{(return 1)+2}",
        ] {
            roundtrip(src);
        }
    }

    #[test]
    fn same_group_chains_are_left_associative() {
        let p = ok("fn f()->i64{1-2+3}");
        let tail = p.functions[0].body.tail.as_ref().unwrap();
        let ExprKind::Binary { op, lhs, .. } = &tail.kind else {
            panic!()
        };
        assert_eq!(*op, BinaryOp::Add);
        assert!(matches!(
            lhs.kind,
            ExprKind::Binary {
                op: BinaryOp::Sub,
                ..
            }
        ));
    }

    #[test]
    fn rejects_ambiguous_operator_mixes() {
        ok("fn f()->i64{1+2*3}");
        assert_eq!(err_codes("fn f()->i64{1&2|3}"), vec![codes::MIXED_OPERATORS]);
        assert_eq!(err_codes("fn f()->i64{1<<2+3}"), vec![codes::MIXED_OPERATORS]);
        assert_eq!(err_codes("fn f()->bool{1<2<3}"), vec![codes::CHAINED_COMPARISON]);
        assert_eq!(
            err_codes("fn f()->bool{true&&false||true}"),
            vec![codes::MIXED_LOGICAL]
        );
    }

    #[test]
    fn grouping_suggestions_are_well_formed() {
        let suggested = |src: &str| -> Vec<String> {
            let (_, d) = parse_source(src);
            d[0].suggestions
                .iter()
                .map(|s| {
                    let mut edits = s.edits.clone();
                    edits.sort_by_key(|e| std::cmp::Reverse(e.span.start));
                    let mut out = src.to_string();
                    for e in edits {
                        out.replace_range(e.span.start as usize..e.span.end as usize, &e.text);
                    }
                    out
                })
                .collect()
        };
        for (src, want) in [
            (
                "fn f()->i64{1&2+3}",
                ["fn f()->i64{(1&2)+3}", "fn f()->i64{1&(2+3)}"],
            ),
            (
                "fn f()->i64{1+2*3&4}",
                ["fn f()->i64{(1+2*3)&4}", "fn f()->i64{1+2*(3&4)}"],
            ),
            (
                "fn f()->i64{1*2<<3}",
                ["fn f()->i64{(1*2)<<3}", "fn f()->i64{1*(2<<3)}"],
            ),
        ] {
            let got = suggested(src);
            assert_eq!(got, want, "{src}");
            for s in &got {
                ok(s);
            }
        }
    }

    #[test]
    fn reports_one_error_per_function_and_recovers() {
        let codes = err_codes("fn a(){1+} fn b()->i64{2} fn c(){let=}");
        assert_eq!(codes, vec![codes::UNEXPECTED_TOKEN, codes::UNEXPECTED_TOKEN]);
    }

    #[test]
    fn missing_semicolon() {
        assert_eq!(err_codes("fn f(){f() f()}"), vec![codes::MISSING_SEMICOLON]);
        assert_eq!(err_codes("fn f(){let x=1 x}"), vec![codes::UNEXPECTED_TOKEN]);
    }

    #[test]
    fn rejects_invalid_assignment_target() {
        assert_eq!(err_codes("fn f(){1=2;}"), vec![codes::INVALID_ASSIGN_TARGET]);
    }

    #[test]
    fn nesting_limit_is_enforced() {
        let deep = format!("fn f()->i64{{{}1{}}}", "(".repeat(500), ")".repeat(500));
        assert_eq!(err_codes(&deep), vec![codes::NESTING_TOO_DEEP]);
        let unary = format!("fn f()->i64{{{}1}}", "-".repeat(500));
        assert_eq!(err_codes(&unary), vec![codes::NESTING_TOO_DEEP]);
    }

    #[test]
    fn literal_too_large() {
        assert_eq!(
            err_codes("fn f()->u64{18446744073709551616}"),
            vec![codes::LITERAL_TOO_LARGE]
        );
        ok("fn f()->u64{18446744073709551615}");
        ok("fn f()->u64{0xffffffffffffffff}");
    }

    /// Small deterministic PRNG so the robustness tests need no dependencies.
    struct XorShift(u64);
    impl XorShift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    #[test]
    fn never_panics_on_mutated_input() {
        let seed_programs = [
            "fn gcd(a:i64,b:i64)->i64{var x=a;var y=b;while y!=0{let t=x%y;x=y;y=t;}x}",
            "fn main(){for i in 0..10{if i%2==0{print(i);}}let a=[1,2,3];print(a[1]);}",
            "fn f(x:f64)->i64{i64(x*2.5e3)+(-3)}",
        ];
        let alphabet: &[u8] = b"fn(){}[];:,=+-*/%&|^<>!.0123456789abcxyz_ \n\"'#@\\\xc3\xa9";
        let mut rng = XorShift(0x9e3779b97f4a7c15);
        for _ in 0..4000 {
            let base = seed_programs[(rng.next() % seed_programs.len() as u64) as usize];
            let mut bytes = base.as_bytes().to_vec();
            for _ in 0..(1 + rng.next() % 6) {
                let pos = (rng.next() % (bytes.len() as u64 + 1)) as usize;
                match rng.next() % 3 {
                    0 if pos < bytes.len() => {
                        bytes.remove(pos);
                    }
                    1 if pos < bytes.len() => {
                        bytes[pos] = alphabet[(rng.next() % alphabet.len() as u64) as usize];
                    }
                    _ => bytes.insert(pos, alphabet[(rng.next() % alphabet.len() as u64) as usize]),
                }
            }
            let text = String::from_utf8_lossy(&bytes);
            let (p, d) = parse_source(&text);
            if d.is_empty() {
                // Anything that parses must also print and re-parse cleanly.
                let c = print_program(&p, Style::Compact);
                assert_eq!(print_program(&ok(&c), Style::Compact), c, "from {text:?}");
            }
        }
    }
}
