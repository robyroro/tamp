//! The text `print` writes for a float (SPECIFICATION.md §5.6).
//!
//! The digits are the shortest decimal that reads back to the same value at
//! the value's own type; among equally short candidates, the one closest to
//! the exact value, and of two equally close, the one of larger magnitude. The interpreter takes them from Rust's `{:e}`
//! formatting, which has that property; the native runtime computes them
//! with its own implementation, and tests compare the two.

/// Formats an `f64` without the trailing newline.
pub fn format_f64(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf" } else { "inf" }.into();
    }
    let (digits, exp) = split_scientific(&format!("{:e}", x.abs()));
    layout(x.is_sign_negative(), &digits, exp)
}

/// Formats an `f32` without the trailing newline. The digits are shortest
/// for `f32`, not for the value widened to `f64`.
pub fn format_f32(x: f32) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf" } else { "inf" }.into();
    }
    let (digits, exp) = split_scientific(&format!("{:e}", x.abs()));
    layout(x.is_sign_negative(), &digits, exp)
}

/// Splits Rust's `{:e}` output (`1.25e-7`, `3e0`) into significant digits
/// and the exponent of the first digit.
pub fn split_scientific(s: &str) -> (String, i32) {
    let (mantissa, exp) = s.split_once('e').expect("`{:e}` output has an exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    (digits, exp.parse().expect("`{:e}` exponent is an integer"))
}

/// Lays out significant digits `d1 d2 … dn` (no trailing zeros, or just
/// `0`) whose value is `d1.d2…dn × 10^exp`: positional when
/// `-4 <= exp <= 15`, otherwise scientific. Both forms always have a digit
/// on each side of the point, so every result is a Tamp float literal
/// (after an optional `-`).
pub fn layout(negative: bool, digits: &str, exp: i32) -> String {
    let mut s = String::new();
    if negative {
        s.push('-');
    }
    let n = digits.len() as i32;
    if (-4..=15).contains(&exp) {
        if exp >= 0 {
            let int_len = exp + 1;
            for k in 0..int_len {
                s.push(if k < n {
                    digits.as_bytes()[k as usize] as char
                } else {
                    '0'
                });
            }
            s.push('.');
            if n > int_len {
                s.push_str(&digits[int_len as usize..]);
            } else {
                s.push('0');
            }
        } else {
            s.push_str("0.");
            for _ in 0..(-exp - 1) {
                s.push('0');
            }
            s.push_str(digits);
        }
    } else {
        s.push_str(&digits[..1]);
        s.push('.');
        s.push_str(if n > 1 { &digits[1..] } else { "0" });
        s.push('e');
        s.push_str(&exp.to_string());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_examples() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (-2.5, "-2.5"),
            (0.1, "0.1"),
            (0.1 + 0.2, "0.30000000000000004"),
            (100.0, "100.0"),
            (123456.789, "123456.789"),
            (1e15, "1000000000000000.0"),
            (9007199254740993.0, "9007199254740992.0"),
            (1e16, "1.0e16"),
            (1.5e300, "1.5e300"),
            (0.0001, "0.0001"),
            (0.00012, "0.00012"),
            (0.00001, "1.0e-5"),
            (5e-324, "5.0e-324"),
            (f64::MAX, "1.7976931348623157e308"),
            (f64::MIN_POSITIVE, "2.2250738585072014e-308"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
            (-f64::NAN, "nan"),
        ];
        for (x, want) in cases {
            assert_eq!(format_f64(*x), *want, "{x:e}");
        }
        assert_eq!(format_f32(0.1), "0.1");
        assert_eq!(format_f32(16777216.0), "16777216.0");
        assert_eq!(format_f32(f32::MAX), "3.4028235e38");
        assert_eq!(format_f32(1e-45), "1.0e-45");
        // Exact ties between two shortest candidates take the larger one:
        // 2^-25 = 2.98023223876953125e-8, and the f32 312985.125.
        assert_eq!(format_f64(2f64.powi(-25)), "2.9802322387695313e-8");
        // 0x4898_d324 is exactly 312985.125.
        assert_eq!(format_f32(f32::from_bits(0x4898_d324)), "312985.13");
    }

    /// Every finite output reads back as the same value.
    #[test]
    fn output_round_trips() {
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let v = f64::from_bits(x);
            if v.is_finite() {
                assert_eq!(format_f64(v).parse::<f64>().unwrap().to_bits(), x);
            }
            let w = f32::from_bits(x as u32);
            if w.is_finite() {
                assert_eq!(format_f32(w).parse::<f32>().unwrap().to_bits(), x as u32);
            }
        }
    }
}
