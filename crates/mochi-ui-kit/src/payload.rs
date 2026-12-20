//! Parse a view payload or a module state into the view's own type, as
//! leniently as QML reads `payload?.x ?? default`: a field of the wrong type
//! keeps its default, the others still parse, and the view never fails.
//!
//! ```ignore
//! #[derive(Deserialize, Default)]
//! #[serde(default)]
//! struct Payload { title: String, level: f32 }
//!
//! let payload: Payload = kit::payload::payload(value);
//! ```

use std::any::type_name;
use std::cell::RefCell;
use std::collections::HashSet;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// `value` as `T`. `null` gives the default quietly. When the whole value
/// doesn't fit, an object keeps every field that does, and the rest keep
/// their defaults; each field that doesn't fit is logged once.
pub fn payload<T: DeserializeOwned + Default>(value: &Value) -> T {
    if value.is_null() {
        return T::default();
    }
    match T::deserialize(value) {
        Ok(parsed) => parsed,
        Err(error) => salvage(value, &error.to_string()),
    }
}

/// Like [`payload`], from an optional value, such as `Daemon::state`.
pub fn payload_or_default<T: DeserializeOwned + Default>(value: Option<&Value>) -> T {
    value.map(payload).unwrap_or_default()
}

/// Keep the fields of `value` that parse, one at a time, in order.
fn salvage<T: DeserializeOwned + Default>(value: &Value, error: &str) -> T {
    let Value::Object(fields) = value else {
        warn_once::<T>("", error);
        return T::default();
    };
    let mut kept = Map::new();
    let mut parsed = None;
    for (key, field) in fields {
        kept.insert(key.clone(), field.clone());
        match T::deserialize(&Value::Object(kept.clone())) {
            Ok(value) => parsed = Some(value),
            Err(error) => {
                kept.remove(key);
                warn_once::<T>(key, &error.to_string());
            }
        }
    }
    match parsed {
        Some(parsed) => parsed,
        None => T::deserialize(&Value::Object(Map::new())).unwrap_or_default(),
    }
}

/// Log a mismatch once per type and field, since payloads parse on every
/// update.
fn warn_once<T>(field: &str, error: &str) {
    thread_local! {
        static SEEN: RefCell<HashSet<(&'static str, String)>> = RefCell::default();
    }
    let ty = type_name::<T>();
    let first = SEEN.with(|seen| seen.borrow_mut().insert((ty, field.to_owned())));
    if first {
        if field.is_empty() {
            log::warn!("payload for {ty} doesn't fit, using the default: {error}");
        } else {
            log::warn!("payload field {field:?} for {ty} doesn't fit, using its default: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;

    use super::*;

    #[derive(Debug, Default, PartialEq, Deserialize)]
    #[serde(default)]
    struct Volume {
        level: f32,
        muted: bool,
        name: String,
    }

    #[test]
    fn a_fitting_payload_parses() {
        let volume: Volume = payload(&json!({"level": 0.5, "muted": true, "name": "Speakers"}));
        assert_eq!(
            volume,
            Volume {
                level: 0.5,
                muted: true,
                name: "Speakers".into()
            }
        );
    }

    #[test]
    fn null_and_missing_fields_default() {
        assert_eq!(payload::<Volume>(&Value::Null), Volume::default());
        let volume: Volume = payload(&json!({"level": 0.25}));
        assert_eq!(volume.level, 0.25);
        assert!(!volume.muted);
    }

    #[test]
    fn a_wrong_field_keeps_its_default_and_the_others_parse() {
        let volume: Volume = payload(&json!({"level": "loud", "muted": true, "name": "Hi"}));
        assert_eq!(
            volume,
            Volume {
                level: 0.,
                muted: true,
                name: "Hi".into()
            }
        );
    }

    #[test]
    fn a_wrong_shape_defaults() {
        assert_eq!(payload::<Volume>(&json!([1, 2])), Volume::default());
        assert_eq!(payload::<Volume>(&json!("text")), Volume::default());
        assert_eq!(payload_or_default::<Volume>(None), Volume::default());
    }
}
