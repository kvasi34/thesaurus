//! Integer parsing

/// Parses `bytes` as a base-10 signed 64-bit integer, following the rules of Redis' `string2ll()`.
///
/// Stricter than `str::parse::<i64>()`: a leading `+`, leading zeros, `-0` and any whitespace are
/// rejected. Returns `None` if the input is not an integer or does not fit in an `i64`.
pub fn parse_i64_strict(bytes: &[u8]) -> Option<i64> {
    // "0" is the only number allowed to start with a zero
    if bytes == b"0" {
        return Some(0);
    }

    let (negative, digits) = match bytes.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, bytes),
    };

    // First digit must be 1-9; this rejects "", "-", "-0" and leading zeros
    if !matches!(digits.first(), Some(b'1'..=b'9')) {
        return None;
    }

    // Negative numbers are accumulated downwards so i64::MIN parses without overflowing
    digits.iter().try_fold(0i64, |acc, &b| {
        if !b.is_ascii_digit() {
            return None;
        }

        let digit = (b - b'0') as i64;
        let acc = acc.checked_mul(10)?;
        if negative {
            acc.checked_sub(digit)
        } else {
            acc.checked_add(digit)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_i64_strict_accepts_zero() {
        assert_eq!(parse_i64_strict(b"0"), Some(0));
    }

    #[test]
    fn test_parse_i64_strict_accepts_positive_integers() {
        assert_eq!(parse_i64_strict(b"7"), Some(7));
        assert_eq!(parse_i64_strict(b"10"), Some(10));
        assert_eq!(parse_i64_strict(b"1000000"), Some(1_000_000));
    }

    #[test]
    fn test_parse_i64_strict_accepts_negative_integers() {
        assert_eq!(parse_i64_strict(b"-1"), Some(-1));
        assert_eq!(parse_i64_strict(b"-120"), Some(-120));
    }

    #[test]
    fn test_parse_i64_strict_accepts_i64_bounds() {
        assert_eq!(parse_i64_strict(b"9223372036854775807"), Some(i64::MAX));
        assert_eq!(parse_i64_strict(b"-9223372036854775808"), Some(i64::MIN));
    }

    #[test]
    fn test_parse_i64_strict_rejects_out_of_range() {
        assert_eq!(parse_i64_strict(b"9223372036854775808"), None);
        assert_eq!(parse_i64_strict(b"-9223372036854775809"), None);
        assert_eq!(parse_i64_strict(b"99999999999999999999999"), None);
    }

    #[test]
    fn test_parse_i64_strict_rejects_empty_and_lone_signs() {
        assert_eq!(parse_i64_strict(b""), None);
        assert_eq!(parse_i64_strict(b"-"), None);
        assert_eq!(parse_i64_strict(b"+"), None);
        assert_eq!(parse_i64_strict(b"--1"), None);
    }

    #[test]
    fn test_parse_i64_strict_rejects_leading_plus() {
        assert_eq!(parse_i64_strict(b"+5"), None);
    }

    #[test]
    fn test_parse_i64_strict_rejects_leading_zeros() {
        assert_eq!(parse_i64_strict(b"00"), None);
        assert_eq!(parse_i64_strict(b"007"), None);
        assert_eq!(parse_i64_strict(b"-01"), None);
    }

    #[test]
    fn test_parse_i64_strict_rejects_negative_zero() {
        assert_eq!(parse_i64_strict(b"-0"), None);
    }

    #[test]
    fn test_parse_i64_strict_rejects_whitespace() {
        assert_eq!(parse_i64_strict(b" 1"), None);
        assert_eq!(parse_i64_strict(b"1 "), None);
        assert_eq!(parse_i64_strict(b"1 2"), None);
        assert_eq!(parse_i64_strict(b"1\r\n"), None);
    }

    #[test]
    fn test_parse_i64_strict_rejects_non_integers() {
        assert_eq!(parse_i64_strict(b"hello"), None);
        assert_eq!(parse_i64_strict(b"12abc"), None);
        assert_eq!(parse_i64_strict(b"1.5"), None);
        assert_eq!(parse_i64_strict(b"1e3"), None);
        assert_eq!(parse_i64_strict(b"0x10"), None);
        assert_eq!(parse_i64_strict(b"1-"), None);
    }

    #[test]
    fn test_parse_i64_strict_rejects_non_ascii_bytes() {
        assert_eq!(parse_i64_strict("１２".as_bytes()), None); // full-width digits
        assert_eq!(parse_i64_strict(b"1\xff"), None);
    }
}
