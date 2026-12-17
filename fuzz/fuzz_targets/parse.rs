//! Lexer, parser, diagnostics and canonical printer on arbitrary input.
//!
//! For any UTF-8 input: parsing does not panic; every diagnostic span and
//! suggestion edit lies inside the source on character boundaries, and
//! rendering the diagnostics does not panic. For input that parses: both
//! printed styles parse again, compact printing is a fixpoint, and the
//! pretty style prints back to the same compact text.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tamp_diagnostics::{Diagnostic, LineIndex, Span, render_human, render_json};
use tamp_syntax::parse_source;
use tamp_syntax::printer::{Style, print_program};

fn check_span(src: &str, s: Span, what: &str) {
    let (a, b) = (s.start as usize, s.end as usize);
    assert!(a <= b && b <= src.len(), "{what} span {a}..{b} outside a {}-byte source", src.len());
    assert!(
        src.is_char_boundary(a) && src.is_char_boundary(b),
        "{what} span {a}..{b} not on character boundaries"
    );
}

/// Checks spans and renders diagnostics as the CLI does.
fn check_diagnostics(src: &str, diags: &[Diagnostic]) {
    let index = LineIndex::new(src);
    for d in diags {
        if let Some(s) = d.span {
            check_span(src, s, "diagnostic");
        }
        for sug in &d.suggestions {
            for e in &sug.edits {
                check_span(src, e.span, "suggestion edit");
            }
        }
        render_human(d, "fuzz.tamp", Some(src));
        render_json(d, "fuzz.tamp", Some(&index));
    }
}

fn reparse(text: &str) -> tamp_syntax::ast::Program {
    let (p, d) = parse_source(text);
    assert!(
        !d.iter().any(Diagnostic::is_error),
        "printed program does not parse:\n{text}\n{d:#?}"
    );
    p
}

fuzz_target!(|data: &[u8]| {
    let Ok(src) = std::str::from_utf8(data) else {
        return;
    };
    let (p, d) = parse_source(src);
    check_diagnostics(src, &d);
    if d.iter().any(Diagnostic::is_error) {
        return;
    }
    let compact = print_program(&p, Style::Compact);
    let pretty = print_program(&p, Style::Pretty);
    assert_eq!(print_program(&reparse(&compact), Style::Compact), compact, "compact is not a fixpoint");
    assert_eq!(
        print_program(&reparse(&pretty), Style::Compact),
        compact,
        "pretty does not print back to compact:\n{pretty}"
    );
    assert_eq!(print_program(&reparse(&pretty), Style::Pretty), pretty, "pretty is not a fixpoint");
});
