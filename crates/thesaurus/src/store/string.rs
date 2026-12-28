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

    /// Increments the number stored at key by a certain value (default is one).
    /// If the key does not exist, it is set to 0 before performing the operation.
    pub fn incr_by(&self, key: &str, delta: i32) -> Result<Option<String>, StoreError> { // Should delta be i32? -0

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
}
