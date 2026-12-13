//! Diagnostics shared by every compiler phase.
//!
//! A [`Diagnostic`] carries a stable [`Code`], the phase that produced it, a
//! byte span into the source, and optional structured fields (expected and
//! actual types, the enclosing function, repair suggestions). Two renderers
//! are provided: [`render_human`] for people and [`render_json`] for tools.
//! The JSON form is specified in `docs/specification/diagnostics.md` and is
//! versioned by [`JSON_SCHEMA_VERSION`].

pub mod codes;

use serde::Serialize;
use std::fmt::Write as _;

pub use codes::Code;

/// Version of the JSON diagnostic schema. Bump on any incompatible change.
pub const JSON_SCHEMA_VERSION: u32 = 1;

/// Half-open byte range `[start, end)` into a source file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: u32, end: u32) -> Span {
        debug_assert!(start <= end);
        Span { start, end }
    }

    /// Smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// Compiler phase that emitted a diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Input,
    Lex,
    Parse,
    Resolve,
    Type,
    Lower,
    Verify,
    Codegen,
    Link,
    Interpret,
}

/// A single text replacement. Applying every edit of a suggestion, in any
/// order, yields the suggested source (edits never overlap).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub span: Span,
    pub text: String,
}

/// A machine-applicable repair. When a diagnostic has several suggestions
/// they are alternatives; tools must pick at most one. Suggestions that would
/// change the meaning the author may have intended (for example, choosing an
/// operator grouping) are offered as alternatives rather than applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub message: String,
    pub edits: Vec<Edit>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub code: Code,
    pub severity: Severity,
    pub phase: Phase,
    pub message: String,
    pub span: Option<Span>,
    pub function: Option<String>,
    pub expected: Option<String>,
    pub actual: Option<String>,
    pub notes: Vec<String>,
    pub suggestions: Vec<Suggestion>,
}

impl Diagnostic {
    pub fn error(code: Code, phase: Phase, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code,
            severity: Severity::Error,
            phase,
            message: message.into(),
            span: None,
            function: None,
            expected: None,
            actual: None,
            notes: Vec::new(),
            suggestions: Vec::new(),
        }
    }

    pub fn with_span(mut self, span: Span) -> Diagnostic {
        self.span = Some(span);
        self
    }

    pub fn with_function(mut self, name: impl Into<String>) -> Diagnostic {
        self.function = Some(name.into());
        self
    }

    pub fn with_types(mut self, expected: impl Into<String>, actual: impl Into<String>) -> Diagnostic {
        self.expected = Some(expected.into());
        self.actual = Some(actual.into());
        self
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Diagnostic {
        self.notes.push(note.into());
        self
    }

    pub fn with_suggestion(mut self, message: impl Into<String>, edits: Vec<Edit>) -> Diagnostic {
        self.suggestions.push(Suggestion {
            message: message.into(),
            edits,
        });
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// Maps byte offsets to 1-based line and column numbers. Columns count bytes;
/// Tamp source outside comments is ASCII, so bytes and characters coincide
/// wherever a span can point.
#[derive(Debug, Clone)]
pub struct LineIndex {
    line_starts: Vec<u32>,
    len: u32,
}

impl LineIndex {
    pub fn new(text: &str) -> LineIndex {
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i as u32 + 1);
            }
        }
        LineIndex {
            line_starts,
            len: text.len() as u32,
        }
    }

    /// Returns `(line, column)`, both 1-based.
    pub fn line_col(&self, offset: u32) -> (u32, u32) {
        let offset = offset.min(self.len);
        let line = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        (line as u32 + 1, offset - self.line_starts[line] + 1)
    }

    fn line_text<'a>(&self, text: &'a str, line: u32) -> &'a str {
        let i = (line - 1) as usize;
        let start = self.line_starts[i] as usize;
        let end = self
            .line_starts
            .get(i + 1)
            .map(|&e| e as usize)
            .unwrap_or(text.len());
        text[start..end].trim_end_matches(['\n', '\r'])
    }
}

#[derive(Serialize)]
struct JsonSpan {
    start: u32,
    end: u32,
    line: u32,
    column: u32,
    end_line: u32,
    end_column: u32,
}

#[derive(Serialize)]
struct JsonEdit<'a> {
    start: u32,
    end: u32,
    text: &'a str,
}

#[derive(Serialize)]
struct JsonSuggestion<'a> {
    message: &'a str,
    edits: Vec<JsonEdit<'a>>,
}

#[derive(Serialize)]
struct JsonDiagnostic<'a> {
    schema: &'static str,
    version: u32,
    code: String,
    severity: Severity,
    phase: Phase,
    message: &'a str,
    file: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    span: Option<JsonSpan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    function: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    actual: Option<&'a str>,
    notes: &'a [String],
    suggestions: Vec<JsonSuggestion<'a>>,
}

/// Renders one diagnostic as a single line of JSON (no trailing newline).
/// Field order is fixed, so output is byte-for-byte deterministic.
pub fn render_json(diag: &Diagnostic, file: &str, index: Option<&LineIndex>) -> String {
    let span = match (diag.span, index) {
        (Some(s), Some(ix)) => {
            let (line, column) = ix.line_col(s.start);
            let (end_line, end_column) = ix.line_col(s.end);
            Some(JsonSpan {
                start: s.start,
                end: s.end,
                line,
                column,
                end_line,
                end_column,
            })
        }
        _ => None,
    };
    let value = JsonDiagnostic {
        schema: "tamp.diagnostic",
        version: JSON_SCHEMA_VERSION,
        code: diag.code.to_string(),
        severity: diag.severity,
        phase: diag.phase,
        message: &diag.message,
        file,
        span,
        function: diag.function.as_deref(),
        expected: diag.expected.as_deref(),
        actual: diag.actual.as_deref(),
        notes: &diag.notes,
        suggestions: diag
            .suggestions
            .iter()
            .map(|s| JsonSuggestion {
                message: &s.message,
                edits: s
                    .edits
                    .iter()
                    .map(|e| JsonEdit {
                        start: e.span.start,
                        end: e.span.end,
                        text: &e.text,
                    })
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_string(&value).expect("diagnostic serialization cannot fail")
}

/// Final line of JSON output: overall status of a compiler invocation.
pub fn render_json_summary(command: &str, diags: &[Diagnostic]) -> String {
    #[derive(Serialize)]
    struct Summary<'a> {
        schema: &'static str,
        version: u32,
        command: &'a str,
        status: &'static str,
        errors: usize,
        warnings: usize,
    }
    let errors = diags.iter().filter(|d| d.is_error()).count();
    let summary = Summary {
        schema: "tamp.summary",
        version: JSON_SCHEMA_VERSION,
        command,
        status: if errors == 0 { "ok" } else { "error" },
        errors,
        warnings: diags.len() - errors,
    };
    serde_json::to_string(&summary).expect("summary serialization cannot fail")
}

/// Renders a diagnostic for people, with the offending source line.
pub fn render_human(diag: &Diagnostic, file: &str, source: Option<&str>) -> String {
    let mut out = String::new();
    let sev = match diag.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    let _ = writeln!(out, "{sev}[{}]: {}", diag.code, diag.message);
    if let (Some(span), Some(src)) = (diag.span, source) {
        let ix = LineIndex::new(src);
        let (line, col) = ix.line_col(span.start);
        let (end_line, end_col) = ix.line_col(span.end);
        let _ = writeln!(out, "  --> {file}:{line}:{col}");
        let text = ix.line_text(src, line);
        let gutter = line.to_string().len();
        let _ = writeln!(out, "{:gutter$} |", "");
        let _ = writeln!(out, "{line} | {text}");
        let width = if end_line == line {
            (end_col.saturating_sub(col)).max(1)
        } else {
            (text.len() as u32 + 1).saturating_sub(col).max(1)
        };
        let _ = writeln!(
            out,
            "{:gutter$} | {}{}",
            "",
            " ".repeat(col as usize - 1),
            "^".repeat(width as usize)
        );
    } else {
        let _ = writeln!(out, "  --> {file}");
    }
    if let Some(f) = &diag.function {
        let _ = writeln!(out, "  = in function: {f}");
    }
    if let (Some(e), Some(a)) = (&diag.expected, &diag.actual) {
        let _ = writeln!(out, "  = expected: {e}, found: {a}");
    }
    for n in &diag.notes {
        let _ = writeln!(out, "  = note: {n}");
    }
    for s in &diag.suggestions {
        let _ = writeln!(out, "  = help: {}", s.message);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_col_is_one_based() {
        let ix = LineIndex::new("ab\ncd\n");
        assert_eq!(ix.line_col(0), (1, 1));
        assert_eq!(ix.line_col(1), (1, 2));
        assert_eq!(ix.line_col(3), (2, 1));
        assert_eq!(ix.line_col(6), (3, 1));
        assert_eq!(ix.line_col(100), (3, 1));
    }

    #[test]
    fn json_is_single_line_and_stable() {
        let d = Diagnostic::error(codes::TYPE_MISMATCH, Phase::Type, "mismatched types")
            .with_span(Span::new(3, 5))
            .with_function("f")
            .with_types("i64", "bool")
            .with_suggestion(
                "convert",
                vec![Edit {
                    span: Span::new(3, 3),
                    text: "i64(".into(),
                }],
            );
        let src = "ab\ncdef";
        let json = render_json(&d, "x.tamp", Some(&LineIndex::new(src)));
        assert!(!json.contains('\n'));
        assert_eq!(
            json,
            r#"{"schema":"tamp.diagnostic","version":1,"code":"TAMP-E0401","severity":"error","phase":"type","message":"mismatched types","file":"x.tamp","span":{"start":3,"end":5,"line":2,"column":1,"end_line":2,"end_column":3},"function":"f","expected":"i64","actual":"bool","notes":[],"suggestions":[{"message":"convert","edits":[{"start":3,"end":3,"text":"i64("}]}]}"#
        );
    }

    #[test]
    fn human_points_at_span() {
        let d = Diagnostic::error(codes::UNKNOWN_NAME, Phase::Resolve, "unknown name `y`")
            .with_span(Span::new(7, 8));
        let out = render_human(&d, "x.tamp", Some("fn f(){y}"));
        assert!(out.contains("x.tamp:1:8"), "{out}");
        assert!(out.contains("|        ^\n"), "{out}");
    }
}
