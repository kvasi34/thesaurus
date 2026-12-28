use crate::errors::StoreError;

use super::{Store, StoreValue};

impl Store {
    /// Returns the string value for `key`.
    /// Returns `Ok(None)` if the key does not exist, `Err(StoreError::WrongType)` if it holds a non-string value.
    pub fn get_string(&self, key: &str) -> Result<Option<String>, StoreError> {
        match self.get(key) {
            Some(StoreValue::Str(s)) => Ok(Some(s)),
            Some(_) => Err(StoreError::WrongType),
            None => Ok(None),
        }
    }

    /// Inserts or overwrites `key` with the string `value`.
    /// Always succeeds regardless of the previous value type.
    pub fn set_string(&self, key: &str, value: &str) {
        self.set(key, StoreValue::Str(value.to_string()));
    }

    /// Returns the string value for `key` and immediately deletes the key.
    /// Returns `Ok(None)` if the key does not exist, `Err(StoreError::WrongType)` if it holds a non-string value.
    pub fn get_del_string(&self, key: &str) -> Result<Option<String>, StoreError> {
        match self.get_del(key) {
            Some(StoreValue::Str(s)) => Ok(Some(s)),
            Some(_) => Err(StoreError::WrongType),
            None => Ok(None),
        }
    }

    /// Increments the number stored at key by a certain value.
    /// If the key does not exist, it is set to 0 before performing the operation.
    pub fn incr_by(&self, key: &str, delta: i64) -> Result<i64, StoreError> {
        let mut guard = self.inner.write().unwrap();
        match guard.get_mut(key) {
            Some(StoreValue::Str(s)) => {
                let current = parse_i64_strict(s.as_bytes()).ok_or(StoreError::NotAnInteger)?;
                let new = current.checked_add(delta).ok_or(StoreError::Overflow)?;
                *s = new.to_string(); // in-place update
                Ok(new)
            }
            Some(_) => Err(StoreError::WrongType),
            None => {
                // Missing or expired: drop any stale TTL so the new key doesn't inherit it
                guard.expiry_index.remove(key);
                guard
                    .data
                    .insert(key.to_string(), StoreValue::Str(delta.to_string()));
                Ok(delta)
            }
        }
    }

    /// Returns the values of all specified keys. For every key that does not hold a string value
    /// or does not exist, `None` is returned. Because of this, the operation never fails.
    pub fn mget(&self, keys: &[String]) -> Vec<Option<String>> {
        let guard = self.inner.read().unwrap();
        keys.iter()
            .map(|key| match guard.get(key) {
                Some(StoreValue::Str(s)) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    /// Sets every key to its value, overwriting any previous value regardless of its type and
    /// clearing any TTL it had. Because of this, the operation never fails.
    ///
    /// Pairs are applied in order, so the last value wins when a key appears more than once.
    /// The whole batch is applied under a single write lock — readers never observe a partial MSET.
    pub fn mset(&self, items: Vec<(String, String)>) {
        let mut guard = self.inner.write().unwrap();
        for (key, value) in items.into_iter() {
            guard.expiry_index.remove(&key);
            guard.data.insert(key, StoreValue::Str(value));
        }
    }
}

/// Parses `bytes` as a base-10 signed 64-bit integer, following the rules of Redis' `string2ll()`.
///
/// Stricter than `str::parse::<i64>()`: a leading `+`, leading zeros, `-0` and any whitespace are
/// rejected. Returns `None` if the input is not an integer or does not fit in an `i64`.
fn parse_i64_strict(bytes: &[u8]) -> Option<i64> {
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
    use std::collections::VecDeque;
    use std::time::{Duration, Instant};

    use super::*;

    fn keys(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn items(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    // mget
    #[test]
    fn test_mget_returns_values_in_requested_order() {
        let store = Store::new();
        store.set_string("a", "1");
        store.set_string("b", "2");
        assert_eq!(
            store.mget(&keys(&["b", "a"])),
            vec![Some("2".to_string()), Some("1".to_string())]
        );
    }

    #[test]
    fn test_mget_returns_none_for_missing_keys() {
        let store = Store::new();
        store.set_string("a", "1");
        assert_eq!(
            store.mget(&keys(&["a", "missing"])),
            vec![Some("1".to_string()), None]
        );
    }

    #[test]
    fn test_mget_returns_none_for_non_string_values() {
        let store = Store::new();
        store.set_string("a", "1");
        store.set("list", StoreValue::List(VecDeque::from(["x".to_string()])));
        assert_eq!(
            store.mget(&keys(&["a", "list"])),
            vec![Some("1".to_string()), None]
        );
    }

    #[test]
    fn test_mget_returns_none_for_expired_key() {
        let store = Store::new();
        store.set_string("a", "1");
        store.set_ttl("a", Instant::now() - Duration::from_secs(1));
        assert_eq!(store.mget(&keys(&["a"])), vec![None]);
    }

    #[test]
    fn test_mget_returns_value_for_key_with_future_expiry() {
        let store = Store::new();
        store.set_string("a", "1");
        store.set_ttl("a", Instant::now() + Duration::from_secs(60));
        assert_eq!(store.mget(&keys(&["a"])), vec![Some("1".to_string())]);
    }

    #[test]
    fn test_mget_repeats_value_for_duplicate_keys() {
        let store = Store::new();
        store.set_string("a", "1");
        assert_eq!(
            store.mget(&keys(&["a", "a"])),
            vec![Some("1".to_string()), Some("1".to_string())]
        );
    }

    #[test]
    fn test_mget_returns_empty_vec_for_no_keys() {
        let store = Store::new();
        store.set_string("a", "1");
        assert_eq!(store.mget(&[]), Vec::<Option<String>>::new());
    }

    // mset
    #[test]
    fn test_mset_sets_all_keys() {
        let store = Store::new();
        store.mset(items(&[("a", "1"), ("b", "2")]));
        assert_eq!(store.get_string("a"), Ok(Some("1".to_string())));
        assert_eq!(store.get_string("b"), Ok(Some("2".to_string())));
        assert_eq!(store.size(), 2);
    }

    #[test]
    fn test_mset_overwrites_existing_string_value() {
        let store = Store::new();
        store.set_string("a", "1");
        store.mset(items(&[("a", "2")]));
        assert_eq!(store.get_string("a"), Ok(Some("2".to_string())));
    }

    #[test]
    fn test_mset_overwrites_non_string_value() {
        let store = Store::new();
        store.set("list", StoreValue::List(VecDeque::from(["x".to_string()])));
        store.mset(items(&[("list", "1")]));
        assert_eq!(store.get_string("list"), Ok(Some("1".to_string())));
    }

    #[test]
    fn test_mset_clears_existing_ttl() {
        let store = Store::new();
        store.set_string("a", "1");
        store.set_ttl("a", Instant::now() + Duration::from_secs(60));
        store.mset(items(&[("a", "2")]));
        assert_eq!(store.get_ttl("a"), None);
        assert_eq!(store.get_string("a"), Ok(Some("2".to_string())));
    }

    #[test]
    fn test_mset_overwrites_expired_key() {
        let store = Store::new();
        store.set_string("a", "1");
        store.set_ttl("a", Instant::now() - Duration::from_secs(1));
        store.mset(items(&[("a", "2")]));
        assert_eq!(store.get_string("a"), Ok(Some("2".to_string())));
    }

    #[test]
    fn test_mset_last_value_wins_for_duplicate_keys() {
        let store = Store::new();
        store.mset(items(&[("a", "1"), ("a", "2")]));
        assert_eq!(store.get_string("a"), Ok(Some("2".to_string())));
        assert_eq!(store.size(), 1);
    }

    #[test]
    fn test_mset_leaves_other_keys_untouched() {
        let store = Store::new();
        store.set_string("a", "1");
        store.set_ttl("a", Instant::now() + Duration::from_secs(60));
        store.mset(items(&[("b", "2")]));
        assert_eq!(store.get_string("a"), Ok(Some("1".to_string())));
        assert!(store.get_ttl("a").is_some());
    }

    #[test]
    fn test_mset_sets_empty_value() {
        let store = Store::new();
        store.mset(items(&[("a", "")]));
        assert_eq!(store.get_string("a"), Ok(Some("".to_string())));
    }

    #[test]
    fn test_mset_with_no_items_is_a_noop() {
        let store = Store::new();
        store.set_string("a", "1");
        store.mset(Vec::new());
        assert_eq!(store.get_string("a"), Ok(Some("1".to_string())));
        assert_eq!(store.size(), 1);
    }

    // incr_by
    #[test]
    fn test_incr_by_missing_key_starts_from_zero() {
        let store = Store::new();
        assert_eq!(store.incr_by("a", 1), Ok(1));
        assert_eq!(store.get_string("a"), Ok(Some("1".to_string())));
    }

    #[test]
    fn test_incr_by_missing_key_with_custom_delta() {
        let store = Store::new();
        assert_eq!(store.incr_by("a", -5), Ok(-5));
        assert_eq!(store.get_string("a"), Ok(Some("-5".to_string())));
    }

    #[test]
    fn test_incr_by_increments_existing_value() {
        let store = Store::new();
        store.set_string("a", "10");
        assert_eq!(store.incr_by("a", 1), Ok(11));
        assert_eq!(store.get_string("a"), Ok(Some("11".to_string())));
    }

    #[test]
    fn test_incr_by_repeated_calls_accumulate() {
        let store = Store::new();
        assert_eq!(store.incr_by("a", 1), Ok(1));
        assert_eq!(store.incr_by("a", 1), Ok(2));
        assert_eq!(store.incr_by("a", 1), Ok(3));
        assert_eq!(store.get_string("a"), Ok(Some("3".to_string())));
    }

    #[test]
    fn test_incr_by_negative_delta_decrements() {
        let store = Store::new();
        store.set_string("a", "10");
        assert_eq!(store.incr_by("a", -3), Ok(7));
        assert_eq!(store.get_string("a"), Ok(Some("7".to_string())));
    }

    #[test]
    fn test_incr_by_can_reach_zero() {
        let store = Store::new();
        store.set_string("a", "-1");
        assert_eq!(store.incr_by("a", 1), Ok(0));
        assert_eq!(store.get_string("a"), Ok(Some("0".to_string())));
    }

    #[test]
    fn test_incr_by_preserves_existing_ttl() {
        let store = Store::new();
        let deadline = Instant::now() + Duration::from_secs(60);
        store.set_string("a", "10");
        store.set_ttl("a", deadline);
        assert_eq!(store.incr_by("a", 1), Ok(11));
        assert_eq!(store.get_ttl("a"), Some(deadline));
    }

    #[test]
    fn test_incr_by_expired_key_restarts_without_ttl() {
        let store = Store::new();
        store.set_string("a", "10");
        store.set_ttl("a", Instant::now() - Duration::from_secs(1));
        assert_eq!(store.incr_by("a", 1), Ok(1));
        assert_eq!(store.get_string("a"), Ok(Some("1".to_string())));
        assert_eq!(store.get_ttl("a"), None);
    }

    #[test]
    fn test_incr_by_non_integer_value_returns_not_an_integer() {
        let store = Store::new();
        store.set_string("a", "hello");
        assert_eq!(store.incr_by("a", 1), Err(StoreError::NotAnInteger));
        assert_eq!(store.get_string("a"), Ok(Some("hello".to_string())));
    }

    #[test]
    fn test_incr_by_empty_value_returns_not_an_integer() {
        let store = Store::new();
        store.set_string("a", "");
        assert_eq!(store.incr_by("a", 1), Err(StoreError::NotAnInteger));
        assert_eq!(store.get_string("a"), Ok(Some("".to_string())));
    }

    #[test]
    fn test_incr_by_non_strict_integer_returns_not_an_integer() {
        let store = Store::new();
        store.set_string("a", "+5");
        store.set_string("b", "007");
        assert_eq!(store.incr_by("a", 1), Err(StoreError::NotAnInteger));
        assert_eq!(store.incr_by("b", 1), Err(StoreError::NotAnInteger));
    }

    #[test]
    fn test_incr_by_out_of_range_value_returns_not_an_integer() {
        let store = Store::new();
        store.set_string("a", "9223372036854775808");
        assert_eq!(store.incr_by("a", 1), Err(StoreError::NotAnInteger));
    }

    #[test]
    fn test_incr_by_non_string_value_returns_wrong_type() {
        let store = Store::new();
        store.set("list", StoreValue::List(VecDeque::from(["x".to_string()])));
        assert_eq!(store.incr_by("list", 1), Err(StoreError::WrongType));
        assert_eq!(store.get_string("list"), Err(StoreError::WrongType));
    }

    #[test]
    fn test_incr_by_overflow_leaves_value_unchanged() {
        let store = Store::new();
        store.set_string("a", "9223372036854775807");
        assert_eq!(store.incr_by("a", 1), Err(StoreError::Overflow));
        assert_eq!(
            store.get_string("a"),
            Ok(Some("9223372036854775807".to_string()))
        );
    }

    #[test]
    fn test_incr_by_underflow_leaves_value_unchanged() {
        let store = Store::new();
        store.set_string("a", "-9223372036854775808");
        assert_eq!(store.incr_by("a", -1), Err(StoreError::Overflow));
        assert_eq!(
            store.get_string("a"),
            Ok(Some("-9223372036854775808".to_string()))
        );
    }

    // parse_i64_strict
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
