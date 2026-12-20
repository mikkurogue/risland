//! Reading loosely typed D-Bus values. Senders disagree on integer widths and
//! wrap values in variants, so every reader looks through both.

use zbus::zvariant::Value;

/// Looks through `v` (variants of variants included) to the value inside.
pub fn unwrap<'a>(v: &'a Value<'a>) -> &'a Value<'a> {
    match v {
        Value::Value(inner) => unwrap(inner),
        other => other,
    }
}

pub fn as_str<'a>(v: &'a Value<'a>) -> Option<&'a str> {
    match unwrap(v) {
        Value::Str(s) => Some(s.as_str()),
        Value::ObjectPath(p) => Some(p.as_str()),
        _ => None,
    }
}

pub fn as_bool(v: &Value<'_>) -> Option<bool> {
    match unwrap(v) {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

pub fn as_f64(v: &Value<'_>) -> Option<f64> {
    match unwrap(v) {
        Value::F64(x) => Some(*x),
        other => as_i64(other).map(|x| x as f64),
    }
}

pub fn as_i64(v: &Value<'_>) -> Option<i64> {
    match unwrap(v) {
        Value::I64(x) => Some(*x),
        Value::U64(x) => i64::try_from(*x).ok(),
        Value::I32(x) => Some(i64::from(*x)),
        Value::U32(x) => Some(i64::from(*x)),
        Value::I16(x) => Some(i64::from(*x)),
        Value::U16(x) => Some(i64::from(*x)),
        Value::U8(x) => Some(i64::from(*x)),
        Value::F64(x) if x.is_finite() => Some(*x as i64),
        _ => None,
    }
}

/// A list of strings, or a single string as a list of one.
pub fn as_strings(v: &Value<'_>) -> Vec<String> {
    match unwrap(v) {
        Value::Array(items) => items
            .inner()
            .iter()
            .filter_map(as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        other => as_str(other)
            .map(|s| vec![s.to_owned()])
            .unwrap_or_default(),
    }
}

/// A byte array.
pub fn as_bytes(v: &Value<'_>) -> Option<Vec<u8>> {
    match unwrap(v) {
        Value::Array(items) => items
            .inner()
            .iter()
            .map(|b| match unwrap(b) {
                Value::U8(b) => Some(*b),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

/// The fields of a struct value.
pub fn fields<'a>(v: &'a Value<'a>) -> Option<&'a [Value<'a>]> {
    match unwrap(v) {
        Value::Structure(s) => Some(s.fields()),
        _ => None,
    }
}

/// The elements of an array value.
pub fn items<'a>(v: &'a Value<'a>) -> &'a [Value<'a>] {
    match unwrap(v) {
        Value::Array(a) => a.inner(),
        _ => &[],
    }
}

/// The value under `key` in a string-keyed dictionary.
pub fn dict_get<'a>(v: &'a Value<'a>, key: &str) -> Option<&'a Value<'a>> {
    match unwrap(v) {
        Value::Dict(dict) => dict
            .iter()
            .find(|(k, _)| as_str(k) == Some(key))
            .map(|(_, v)| v),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::zvariant::Value;

    use super::{as_bytes, as_i64, as_strings, dict_get};

    #[test]
    fn reads_any_integer_type() {
        let cases = [
            Value::I64(5),
            Value::U64(5),
            Value::I32(5),
            Value::U32(5),
            Value::F64(5.0),
            Value::Value(Box::new(Value::I64(5))),
        ];
        for v in &cases {
            assert_eq!(as_i64(v), Some(5), "{v:?} should read as 5");
        }
        assert_eq!(as_i64(&Value::from("x")), None, "strings are not numbers");
    }

    #[test]
    fn reads_dicts_lists_and_bytes() {
        let mut meta: HashMap<&str, Value<'_>> = HashMap::new();
        meta.insert("xesam:artist", Value::from(vec!["A", "B"]));
        let meta = Value::from(meta);
        let artists = dict_get(&meta, "xesam:artist").map(as_strings);
        assert_eq!(
            artists,
            Some(vec!["A".to_owned(), "B".to_owned()]),
            "artists"
        );
        assert!(dict_get(&meta, "missing").is_none(), "missing key");
        assert_eq!(
            as_bytes(&Value::from(vec![1_u8, 2])),
            Some(vec![1, 2]),
            "bytes"
        );
    }
}
