use std::time::{Duration, Instant};

use log::trace;
use xxhash_rust::xxh3::xxh3_64;

use crate::command::SetCondition::{self, IfDeq, IfDne, IfEq, IfNe, NX, XX};
use crate::command::SetExpiry::{self, Ex, ExAt, KeepTtl, Px, PxAt};
use crate::resp2::RespValue::{self, BulkString};

use super::Executor;

impl Executor {
    pub(super) fn get(&self, key: &str) -> RespValue {
        let value = self.store.get_string(key);
        trace!("GET {}: {:?}", key, value);
        match value {
            Ok(Some(s)) => BulkString(Some(s)),
            Ok(None) => BulkString(None),
            Err(e) => RespValue::SimpleError(e.to_string()),
        }
    }

    pub(super) fn set(
        &self,
        key: &str,
        value: &str,
        condition: &Option<SetCondition>,
        expiry: &Option<SetExpiry>,
        get: bool,
    ) -> RespValue {
        trace!("SET {} = {}", key, value);
        let prev = match self.store.get_string(key) {
            Ok(s) => s,
            Err(e) => return RespValue::SimpleError(e.to_string()),
        };

        // Handle SET command conditions
        let condition_met = match condition {
            None => true,
            Some(NX) => prev.is_none(),
            Some(XX) => prev.is_some(),
            Some(IfEq(s)) => prev.as_deref().is_some_and(|v| v == s),
            Some(IfNe(s)) => prev.as_deref().is_some_and(|v| v != s),
            Some(IfDeq(u)) => prev.as_deref().is_some_and(|v| Self::digest_value(v) == *u),
            Some(IfDne(u)) => prev.as_deref().is_some_and(|v| Self::digest_value(v) != *u),
        };

        if condition_met {
            let prev_ttl = if matches!(expiry, Some(KeepTtl)) {
                self.store.get_ttl(key)
            } else {
                None
            };

            self.store.set_string(key, value);

            // Handle SET command expiry arguments
            match expiry {
                None => {} // TTL already cleared by store.set()
                Some(Ex(secs)) => match Instant::now().checked_add(Duration::from_secs(*secs)) {
                    None => {
                        return RespValue::SimpleError(
                            "ERR invalid expire time in 'set' command".to_string(),
                        );
                    }
                    Some(deadline) => {
                        self.store.set_ttl(key, deadline);
                    }
                },
                Some(Px(millis)) => {
                    match Instant::now().checked_add(Duration::from_millis(*millis)) {
                        None => {
                            return RespValue::SimpleError(
                                "ERR invalid expire time in 'set' command".to_string(),
                            );
                        }
                        Some(deadline) => {
                            self.store.set_ttl(key, deadline);
                        }
                    }
                }
                Some(ExAt(deadline_secs)) => {
                    self.store
                        .set_ttl(key, Self::unix_secs_to_instant(*deadline_secs));
                }
                Some(PxAt(deadline_ms)) => {
                    self.store
                        .set_ttl(key, Self::unix_ms_to_instant(*deadline_ms));
                }
                Some(KeepTtl) => {
                    if let Some(ttl) = prev_ttl {
                        self.store.set_ttl(key, ttl);
                    }
                }
            }
        }

        if get {
            return RespValue::BulkString(prev);
        }

        if condition_met {
            RespValue::SimpleString("OK".to_string())
        } else {
            RespValue::BulkString(None)
        }
    }

    pub(super) fn get_del(&self, key: &str) -> RespValue {
        let value = match self.store.get_del_string(key) {
            Ok(s) => s,
            Err(e) => return RespValue::SimpleError(e.to_string()),
        };
        trace!("GETDEL {}: {:?}", key, value);
        RespValue::BulkString(value)
    }

    pub(super) fn mget(&self, keys: &[String]) -> RespValue {
        // Convert `Vec<Option<String>>` to `RespValue::Array(Vec<RespValue::BulkString>)`
        RespValue::Array(Some(
            self.store
                .mget(keys)
                .iter()
                .map(|value| RespValue::BulkString(value.clone()))
                .collect(),
        ))
    }

    pub(super) fn mset(&self, items: &[(String, String)]) -> RespValue {
        self.store.mset(items.to_owned());

        RespValue::SimpleString("OK".to_string())
    }

    pub(super) fn strlen(&self, key: &str) -> RespValue {
        match self.store.get_string(key) {
            Ok(Some(s)) => RespValue::Integer(s.len() as i64),
            Ok(None) => RespValue::Integer(0),
            Err(e) => RespValue::SimpleError(e.to_string()),
        }
    }

    pub(super) fn incr(&self, key: &str) -> RespValue {
        self.incr_by(key, 1)
    }

    pub(super) fn decr(&self, key: &str) -> RespValue {
        self.incr_by(key, -1)
    }

    pub(super) fn incr_by(&self, key: &str, increment: i64) -> RespValue {
        match self.store.incr_by(key, increment) {
            Ok(n) => RespValue::Integer(n),
            Err(e) => RespValue::SimpleError(e.to_string()),
        }
    }

    pub(super) fn decr_by(&self, key: &str, decrement: i64) -> RespValue {
        // Negating i64::MIN overflows; like Redis, reject it before looking at the key
        let Some(delta) = decrement.checked_neg() else {
            return RespValue::SimpleError("ERR decrement would overflow".to_string());
        };
        self.incr_by(key, delta)
    }

    pub(super) fn digest(&self, key: &str) -> RespValue {
        match self.store.get_string(key) {
            Ok(Some(s)) => RespValue::BulkString(Some(format!("{:016x}", Self::digest_value(&s)))),
            Ok(None) => RespValue::BulkString(None),
            Err(e) => RespValue::SimpleError(e.to_string()),
        }
    }

    fn digest_value(v: &str) -> u64 {
        xxh3_64(v.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::resp2::RespValue;
    use crate::store::Store;

    use super::super::Executor;

    fn executor() -> Executor {
        Executor::new(Store::new(), false)
    }

    fn keys(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn items(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn bulk(s: &str) -> RespValue {
        RespValue::BulkString(Some(s.to_string()))
    }

    fn ok() -> RespValue {
        RespValue::SimpleString("OK".to_string())
    }

    // mget
    #[test]
    fn test_mget_returns_array_of_values_in_requested_order() {
        let ex = executor();
        ex.store.set_string("a", "1");
        ex.store.set_string("b", "2");
        assert_eq!(
            ex.mget(&keys(&["b", "a"])),
            RespValue::Array(Some(vec![bulk("2"), bulk("1")]))
        );
    }

    #[test]
    fn test_mget_returns_null_bulk_string_for_missing_key() {
        let ex = executor();
        ex.store.set_string("a", "1");
        assert_eq!(
            ex.mget(&keys(&["a", "missing"])),
            RespValue::Array(Some(vec![bulk("1"), RespValue::BulkString(None)]))
        );
    }

    #[test]
    fn test_mget_returns_null_bulk_string_on_non_string_key() {
        let ex = executor();
        ex.store.set_string("a", "1");
        ex.sadd("set", &keys(&["x"]));
        assert_eq!(
            ex.mget(&keys(&["a", "set"])),
            RespValue::Array(Some(vec![bulk("1"), RespValue::BulkString(None)]))
        );
    }

    #[test]
    fn test_mget_returns_empty_array_for_no_keys() {
        let ex = executor();
        assert_eq!(ex.mget(&[]), RespValue::Array(Some(Vec::new())));
    }

    // mset
    #[test]
    fn test_mset_returns_ok_and_writes_all_pairs() {
        let ex = executor();
        assert_eq!(ex.mset(&items(&[("a", "1"), ("b", "2")])), ok());
        assert_eq!(ex.get("a"), bulk("1"));
        assert_eq!(ex.get("b"), bulk("2"));
    }

    #[test]
    fn test_mset_overwrites_existing_value() {
        let ex = executor();
        ex.store.set_string("a", "1");
        assert_eq!(ex.mset(&items(&[("a", "2")])), ok());
        assert_eq!(ex.get("a"), bulk("2"));
    }

    #[test]
    fn test_mset_overwrites_non_string_key_without_error() {
        let ex = executor();
        ex.sadd("set", &keys(&["x"]));
        assert_eq!(ex.mset(&items(&[("set", "1")])), ok());
        assert_eq!(ex.get("set"), bulk("1"));
    }

    #[test]
    fn test_mset_clears_existing_ttl() {
        let ex = executor();
        ex.store.set_string("a", "1");
        ex.store
            .set_ttl("a", Instant::now() + Duration::from_secs(60));
        assert_eq!(ex.mset(&items(&[("a", "2")])), ok());
        // TTL replies -1 for a key that exists without an expiry
        assert_eq!(ex.ttl("a"), RespValue::Integer(-1));
    }

    #[test]
    fn test_mset_last_value_wins_for_duplicate_keys() {
        let ex = executor();
        assert_eq!(ex.mset(&items(&[("a", "1"), ("a", "2")])), ok());
        assert_eq!(ex.get("a"), bulk("2"));
    }

    #[test]
    fn test_mset_returns_ok_for_no_items() {
        let ex = executor();
        assert_eq!(ex.mset(&[]), ok());
    }

    // strlen
    #[test]
    fn test_strlen_returns_length_of_string() {
        let ex = executor();
        ex.store.set_string("a", "hello");
        assert_eq!(ex.strlen("a"), RespValue::Integer(5));
    }

    #[test]
    fn test_strlen_returns_zero_on_missing_key() {
        let ex = executor();
        assert_eq!(ex.strlen("missing"), RespValue::Integer(0));
    }

    #[test]
    fn test_strlen_returns_zero_on_empty_string() {
        let ex = executor();
        ex.store.set_string("a", "");
        assert_eq!(ex.strlen("a"), RespValue::Integer(0));
    }

    #[test]
    fn test_strlen_returns_byte_length_for_multibyte_string() {
        let ex = executor();
        // "héllo" is 6 bytes: 'é' is two bytes in UTF-8
        ex.store.set_string("a", "héllo");
        assert_eq!(ex.strlen("a"), RespValue::Integer(6));
    }

    #[test]
    fn test_strlen_reflects_value_after_overwrite() {
        let ex = executor();
        ex.store.set_string("a", "hello");
        assert_eq!(ex.mset(&items(&[("a", "hi")])), ok());
        assert_eq!(ex.strlen("a"), RespValue::Integer(2));
    }

    #[test]
    fn test_strlen_returns_zero_on_expired_key() {
        let ex = executor();
        ex.store.set_string("a", "hello");
        ex.store
            .set_ttl("a", Instant::now() - Duration::from_secs(1));
        assert_eq!(ex.strlen("a"), RespValue::Integer(0));
    }

    #[test]
    fn test_strlen_returns_length_for_key_with_future_expiry() {
        let ex = executor();
        ex.store.set_string("a", "hello");
        ex.store
            .set_ttl("a", Instant::now() + Duration::from_secs(60));
        assert_eq!(ex.strlen("a"), RespValue::Integer(5));
    }

    #[test]
    fn test_strlen_returns_wrongtype_on_non_string_key() {
        let ex = executor();
        ex.sadd("set", &keys(&["x"]));
        assert!(matches!(ex.strlen("set"), RespValue::SimpleError(_)));
    }

    // incr
    #[test]
    fn test_incr_missing_key_returns_one() {
        let ex = executor();
        assert_eq!(ex.incr("a"), RespValue::Integer(1));
        assert_eq!(ex.store.get_string("a"), Ok(Some("1".to_string())));
    }

    #[test]
    fn test_incr_increments_existing_value() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(ex.incr("a"), RespValue::Integer(11));
        assert_eq!(ex.store.get_string("a"), Ok(Some("11".to_string())));
    }

    #[test]
    fn test_incr_repeated_calls_accumulate() {
        let ex = executor();
        assert_eq!(ex.incr("a"), RespValue::Integer(1));
        assert_eq!(ex.incr("a"), RespValue::Integer(2));
        assert_eq!(ex.incr("a"), RespValue::Integer(3));
    }

    #[test]
    fn test_incr_negative_value_can_reach_zero() {
        let ex = executor();
        ex.store.set_string("a", "-1");
        assert_eq!(ex.incr("a"), RespValue::Integer(0));
        assert_eq!(ex.store.get_string("a"), Ok(Some("0".to_string())));
    }

    #[test]
    fn test_incr_result_is_readable_with_get() {
        let ex = executor();
        ex.store.set_string("a", "41");
        assert_eq!(ex.incr("a"), RespValue::Integer(42));
        assert_eq!(ex.get("a"), bulk("42"));
    }

    #[test]
    fn test_incr_preserves_ttl() {
        let ex = executor();
        let deadline = Instant::now() + Duration::from_secs(60);
        ex.store.set_string("a", "10");
        ex.store.set_ttl("a", deadline);
        assert_eq!(ex.incr("a"), RespValue::Integer(11));
        assert_eq!(ex.store.get_ttl("a"), Some(deadline));
    }

    #[test]
    fn test_incr_expired_key_restarts_from_zero() {
        let ex = executor();
        ex.store.set_string("a", "10");
        ex.store
            .set_ttl("a", Instant::now() - Duration::from_secs(1));
        assert_eq!(ex.incr("a"), RespValue::Integer(1));
        assert_eq!(ex.store.get_ttl("a"), None);
    }

    #[test]
    fn test_incr_returns_not_an_integer_error_on_non_numeric_value() {
        let ex = executor();
        ex.store.set_string("a", "hello");
        assert_eq!(
            ex.incr("a"),
            RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
        );
        assert_eq!(ex.store.get_string("a"), Ok(Some("hello".to_string())));
    }

    #[test]
    fn test_incr_returns_not_an_integer_error_on_out_of_range_value() {
        let ex = executor();
        ex.store.set_string("a", "9223372036854775808");
        assert_eq!(
            ex.incr("a"),
            RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
        );
    }

    #[test]
    fn test_incr_returns_overflow_error_on_max_value() {
        let ex = executor();
        ex.store.set_string("a", "9223372036854775807");
        assert_eq!(
            ex.incr("a"),
            RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
        );
        assert_eq!(
            ex.store.get_string("a"),
            Ok(Some("9223372036854775807".to_string()))
        );
    }

    #[test]
    fn test_incr_returns_wrongtype_on_non_string_key() {
        let ex = executor();
        ex.sadd("set", &keys(&["x"]));
        assert_eq!(
            ex.incr("set"),
            RespValue::SimpleError(
                "WRONGTYPE Operation against a key holding the wrong kind of value".to_string()
            )
        );
    }

    // decr
    #[test]
    fn test_decr_missing_key_returns_minus_one() {
        let ex = executor();
        assert_eq!(ex.decr("a"), RespValue::Integer(-1));
        assert_eq!(ex.store.get_string("a"), Ok(Some("-1".to_string())));
    }

    #[test]
    fn test_decr_decrements_existing_value() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(ex.decr("a"), RespValue::Integer(9));
        assert_eq!(ex.store.get_string("a"), Ok(Some("9".to_string())));
    }

    #[test]
    fn test_decr_repeated_calls_accumulate() {
        let ex = executor();
        assert_eq!(ex.decr("a"), RespValue::Integer(-1));
        assert_eq!(ex.decr("a"), RespValue::Integer(-2));
        assert_eq!(ex.decr("a"), RespValue::Integer(-3));
    }

    #[test]
    fn test_decr_positive_value_can_reach_zero() {
        let ex = executor();
        ex.store.set_string("a", "1");
        assert_eq!(ex.decr("a"), RespValue::Integer(0));
        assert_eq!(ex.store.get_string("a"), Ok(Some("0".to_string())));
    }

    #[test]
    fn test_decr_result_is_readable_with_get() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(ex.decr("a"), RespValue::Integer(9));
        assert_eq!(ex.get("a"), bulk("9"));
    }

    #[test]
    fn test_decr_preserves_ttl() {
        let ex = executor();
        let deadline = Instant::now() + Duration::from_secs(60);
        ex.store.set_string("a", "10");
        ex.store.set_ttl("a", deadline);
        assert_eq!(ex.decr("a"), RespValue::Integer(9));
        assert_eq!(ex.store.get_ttl("a"), Some(deadline));
    }

    #[test]
    fn test_decr_expired_key_restarts_from_zero() {
        let ex = executor();
        ex.store.set_string("a", "10");
        ex.store
            .set_ttl("a", Instant::now() - Duration::from_secs(1));
        assert_eq!(ex.decr("a"), RespValue::Integer(-1));
        assert_eq!(ex.store.get_ttl("a"), None);
    }

    #[test]
    fn test_decr_returns_not_an_integer_error_on_non_numeric_value() {
        let ex = executor();
        ex.store.set_string("a", "hello");
        assert_eq!(
            ex.decr("a"),
            RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
        );
        assert_eq!(ex.store.get_string("a"), Ok(Some("hello".to_string())));
    }

    #[test]
    fn test_decr_returns_not_an_integer_error_on_out_of_range_value() {
        let ex = executor();
        ex.store.set_string("a", "9223372036854775808");
        assert_eq!(
            ex.decr("a"),
            RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
        );
        assert_eq!(
            ex.store.get_string("a"),
            Ok(Some("9223372036854775808".to_string()))
        );
    }

    #[test]
    fn test_decr_returns_overflow_error_on_min_value() {
        let ex = executor();
        ex.store.set_string("a", "-9223372036854775808");
        assert_eq!(
            ex.decr("a"),
            RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
        );
        assert_eq!(
            ex.store.get_string("a"),
            Ok(Some("-9223372036854775808".to_string()))
        );
    }

    #[test]
    fn test_decr_returns_wrongtype_on_non_string_key() {
        let ex = executor();
        ex.sadd("set", &keys(&["x"]));
        assert_eq!(
            ex.decr("set"),
            RespValue::SimpleError(
                "WRONGTYPE Operation against a key holding the wrong kind of value".to_string()
            )
        );
    }

    // incr_by
    #[test]
    fn test_incr_by_missing_key_returns_increment() {
        let ex = executor();
        assert_eq!(ex.incr_by("a", 5), RespValue::Integer(5));
        assert_eq!(ex.store.get_string("a"), Ok(Some("5".to_string())));
    }

    #[test]
    fn test_incr_by_increments_existing_value() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(ex.incr_by("a", 5), RespValue::Integer(15));
        assert_eq!(ex.get("a"), bulk("15"));
    }

    #[test]
    fn test_incr_by_negative_increment_subtracts() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(ex.incr_by("a", -3), RespValue::Integer(7));
        assert_eq!(ex.store.get_string("a"), Ok(Some("7".to_string())));
    }

    #[test]
    fn test_incr_by_zero_returns_current_value() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(ex.incr_by("a", 0), RespValue::Integer(10));
        assert_eq!(ex.store.get_string("a"), Ok(Some("10".to_string())));
    }

    #[test]
    fn test_incr_by_can_reach_zero() {
        let ex = executor();
        ex.store.set_string("a", "5");
        assert_eq!(ex.incr_by("a", -5), RespValue::Integer(0));
        assert_eq!(ex.store.get_string("a"), Ok(Some("0".to_string())));
    }

    #[test]
    fn test_incr_by_preserves_ttl() {
        let ex = executor();
        let deadline = Instant::now() + Duration::from_secs(60);
        ex.store.set_string("a", "10");
        ex.store.set_ttl("a", deadline);
        assert_eq!(ex.incr_by("a", 5), RespValue::Integer(15));
        assert_eq!(ex.store.get_ttl("a"), Some(deadline));
    }

    #[test]
    fn test_incr_by_expired_key_restarts_from_increment() {
        let ex = executor();
        ex.store.set_string("a", "10");
        ex.store
            .set_ttl("a", Instant::now() - Duration::from_secs(1));
        assert_eq!(ex.incr_by("a", 5), RespValue::Integer(5));
        assert_eq!(ex.store.get_ttl("a"), None);
    }

    #[test]
    fn test_incr_by_returns_not_an_integer_error_on_non_numeric_value() {
        let ex = executor();
        ex.store.set_string("a", "hello");
        assert_eq!(
            ex.incr_by("a", 5),
            RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
        );
        assert_eq!(ex.store.get_string("a"), Ok(Some("hello".to_string())));
    }

    #[test]
    fn test_incr_by_returns_not_an_integer_error_on_out_of_range_value() {
        let ex = executor();
        ex.store.set_string("a", "9223372036854775808");
        assert_eq!(
            ex.incr_by("a", 5),
            RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
        );
        assert_eq!(
            ex.store.get_string("a"),
            Ok(Some("9223372036854775808".to_string()))
        );
    }

    #[test]
    fn test_incr_by_returns_overflow_error_and_leaves_value_unchanged() {
        let ex = executor();
        ex.store.set_string("a", "9223372036854775800");
        assert_eq!(
            ex.incr_by("a", 100),
            RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
        );
        assert_eq!(
            ex.store.get_string("a"),
            Ok(Some("9223372036854775800".to_string()))
        );
    }

    #[test]
    fn test_incr_by_negative_increment_returns_overflow_error_at_min_value() {
        let ex = executor();
        ex.store.set_string("a", "-9223372036854775808");
        assert_eq!(
            ex.incr_by("a", -1),
            RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
        );
        assert_eq!(
            ex.store.get_string("a"),
            Ok(Some("-9223372036854775808".to_string()))
        );
    }

    #[test]
    fn test_incr_by_returns_wrongtype_on_non_string_key() {
        let ex = executor();
        ex.sadd("set", &keys(&["x"]));
        assert_eq!(
            ex.incr_by("set", 5),
            RespValue::SimpleError(
                "WRONGTYPE Operation against a key holding the wrong kind of value".to_string()
            )
        );
    }

    // decr_by
    #[test]
    fn test_decr_by_missing_key_returns_negated_decrement() {
        let ex = executor();
        assert_eq!(ex.decr_by("a", 3), RespValue::Integer(-3));
        assert_eq!(ex.store.get_string("a"), Ok(Some("-3".to_string())));
    }

    #[test]
    fn test_decr_by_decrements_existing_value() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(ex.decr_by("a", 3), RespValue::Integer(7));
        assert_eq!(ex.get("a"), bulk("7"));
    }

    #[test]
    fn test_decr_by_negative_decrement_adds() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(ex.decr_by("a", -5), RespValue::Integer(15));
        assert_eq!(ex.store.get_string("a"), Ok(Some("15".to_string())));
    }

    #[test]
    fn test_decr_by_can_reach_zero() {
        let ex = executor();
        ex.store.set_string("a", "5");
        assert_eq!(ex.decr_by("a", 5), RespValue::Integer(0));
        assert_eq!(ex.store.get_string("a"), Ok(Some("0".to_string())));
    }

    #[test]
    fn test_decr_by_preserves_ttl() {
        let ex = executor();
        let deadline = Instant::now() + Duration::from_secs(60);
        ex.store.set_string("a", "10");
        ex.store.set_ttl("a", deadline);
        assert_eq!(ex.decr_by("a", 3), RespValue::Integer(7));
        assert_eq!(ex.store.get_ttl("a"), Some(deadline));
    }

    #[test]
    fn test_decr_by_returns_not_an_integer_error_on_non_numeric_value() {
        let ex = executor();
        ex.store.set_string("a", "hello");
        assert_eq!(
            ex.decr_by("a", 3),
            RespValue::SimpleError("ERR value is not an integer or out of range".to_string())
        );
        assert_eq!(ex.store.get_string("a"), Ok(Some("hello".to_string())));
    }

    #[test]
    fn test_decr_by_returns_overflow_error_and_leaves_value_unchanged() {
        let ex = executor();
        ex.store.set_string("a", "-2");
        assert_eq!(
            ex.decr_by("a", i64::MAX),
            RespValue::SimpleError("ERR increment or decrement would overflow".to_string())
        );
        assert_eq!(ex.store.get_string("a"), Ok(Some("-2".to_string())));
    }

    #[test]
    fn test_decr_by_returns_wrongtype_on_non_string_key() {
        let ex = executor();
        ex.sadd("set", &keys(&["x"]));
        assert_eq!(
            ex.decr_by("set", 3),
            RespValue::SimpleError(
                "WRONGTYPE Operation against a key holding the wrong kind of value".to_string()
            )
        );
    }

    #[test]
    fn test_decr_by_min_value_returns_decrement_overflow_without_creating_key() {
        let ex = executor();
        assert_eq!(
            ex.decr_by("a", i64::MIN),
            RespValue::SimpleError("ERR decrement would overflow".to_string())
        );
        assert_eq!(ex.store.get_string("a"), Ok(None));
    }

    #[test]
    fn test_decr_by_min_value_returns_decrement_overflow_on_existing_key() {
        let ex = executor();
        ex.store.set_string("a", "10");
        assert_eq!(
            ex.decr_by("a", i64::MIN),
            RespValue::SimpleError("ERR decrement would overflow".to_string())
        );
        assert_eq!(ex.store.get_string("a"), Ok(Some("10".to_string())));
    }

    #[test]
    fn test_decr_by_min_value_is_checked_before_key_type() {
        let ex = executor();
        ex.sadd("set", &keys(&["x"]));
        // Like Redis, the decrement is rejected before the key is looked up, so no WRONGTYPE
        assert_eq!(
            ex.decr_by("set", i64::MIN),
            RespValue::SimpleError("ERR decrement would overflow".to_string())
        );
    }
}
