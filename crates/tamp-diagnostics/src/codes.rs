//! Registry of stable diagnostic codes.
//!
//! A code, once published, keeps its meaning. Codes are grouped by phase:
//! `E00xx` input limits, `E01xx` lexical, `E02xx` syntax, `E03xx` name
//! resolution, `E04xx` typing, `E05xx` program-level checks, `E08xx`
//! interpreter limits, `E09xx` toolchain, `E99xx` internal compiler errors.
//! Every code listed in [`ALL`] must be documented in
//! `docs/specification/diagnostics.md`; a test enforces this.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Code(pub u16);

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TAMP-E{:04}", self.0)
    }
}

macro_rules! codes {
    ($($name:ident = $num:literal, $slug:literal;)*) => {
        $(pub const $name: Code = Code($num);)*
        /// Every registered code with its short machine-readable name.
        pub const ALL: &[(Code, &str)] = &[$(($name, $slug)),*];
    };
}

codes! {
    SOURCE_TOO_LARGE = 1, "source_too_large";
    SOURCE_NOT_UTF8 = 2, "source_not_utf8";

    INVALID_CHARACTER = 101, "invalid_character";
    NON_ASCII = 102, "non_ascii";
    MALFORMED_NUMBER = 103, "malformed_number";
    LEADING_ZERO = 104, "leading_zero";
    LITERAL_TOO_LARGE = 105, "literal_too_large";

    UNEXPECTED_TOKEN = 201, "unexpected_token";
    MIXED_OPERATORS = 202, "mixed_operators";
    CHAINED_COMPARISON = 203, "chained_comparison";
    MIXED_LOGICAL = 204, "mixed_logical";
    NESTING_TOO_DEEP = 205, "nesting_too_deep";
    INVALID_ASSIGN_TARGET = 206, "invalid_assign_target";
    MISSING_SEMICOLON = 207, "missing_semicolon";
    TOO_MANY_TOKENS = 208, "too_many_tokens";

    UNKNOWN_NAME = 301, "unknown_name";
    DUPLICATE_FUNCTION = 302, "duplicate_function";
    SHADOWED_NAME = 303, "shadowed_name";
    RESERVED_NAME = 304, "reserved_name";
    UNKNOWN_FUNCTION = 305, "unknown_function";
    UNKNOWN_TYPE = 306, "unknown_type";
    LOOP_CONTROL_OUTSIDE_LOOP = 309, "loop_control_outside_loop";

    TYPE_MISMATCH = 401, "type_mismatch";
    LITERAL_OUT_OF_RANGE = 402, "literal_out_of_range";
    ARGUMENT_COUNT = 403, "argument_count";
    INVALID_OPERAND = 404, "invalid_operand";
    ASSIGN_TO_IMMUTABLE = 405, "assign_to_immutable";
    UNUSED_VALUE = 406, "unused_value";
    INVALID_CONVERSION = 407, "invalid_conversion";
    NON_UNIT_STATEMENT = 408, "non_unit_statement";
    INVALID_ARRAY_TYPE = 409, "invalid_array_type";
    UNSUPPORTED_ARRAY_USE = 410, "unsupported_array_use";
    UNSUPPORTED_PRINT_TYPE = 411, "unsupported_print_type";

    MISSING_MAIN = 501, "missing_main";
    INVALID_MAIN = 502, "invalid_main";

    FUEL_EXHAUSTED = 801, "fuel_exhausted";
    CALL_DEPTH_EXCEEDED = 802, "call_depth_exceeded";
    MEMORY_LIMIT_EXCEEDED = 803, "memory_limit_exceeded";

    LINKER_NOT_FOUND = 901, "linker_not_found";
    LINKER_FAILED = 902, "linker_failed";
    OUTPUT_IO = 903, "output_io";
    UNSUPPORTED_TARGET = 904, "unsupported_target";

    IR_VERIFICATION_FAILED = 9901, "ir_verification_failed";
    CODEGEN_FAILED = 9902, "codegen_failed";
    RANGE_PROOF_VIOLATED = 9903, "range_proof_violated";
}

/// Short name of a code, as listed in [`ALL`].
pub fn slug(code: Code) -> Option<&'static str> {
    ALL.iter().find(|(c, _)| *c == code).map(|(_, s)| *s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn codes_and_slugs_are_unique() {
        let mut nums = HashSet::new();
        let mut slugs = HashSet::new();
        for (c, s) in ALL {
            assert!(nums.insert(c.0), "duplicate code {c}");
            assert!(slugs.insert(*s), "duplicate slug {s}");
        }
    }

    #[test]
    fn every_code_is_documented() {
        let doc = include_str!("../../../docs/specification/diagnostics.md");
        for (c, s) in ALL {
            let needle = format!("| `{c}` | `{s}` |");
            assert!(doc.contains(&needle), "{c} ({s}) is missing from diagnostics.md");
        }
    }
}
