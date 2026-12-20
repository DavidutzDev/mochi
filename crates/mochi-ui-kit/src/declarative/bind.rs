//! [`Bind`]: a property that is either a literal or an `=` expression.

use std::borrow::Cow;
use std::marker::PhantomData;
use std::rc::Rc;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::expr::{Env, Expr, to_number, to_text, truthy};

/// A property value: a literal of type `T`, checked when the file loads, or
/// an expression evaluated on every render. A string starting with `=` is an
/// expression; one starting with `==` is the literal text after the first
/// `=`.
#[derive(Debug, Clone)]
pub enum Bind<T> {
    Lit(T),
    Expr(Rc<Expr>, PhantomData<T>),
}

impl<T> Bind<T> {
    /// The expression, for collecting the modules it reads.
    pub fn expr(&self) -> Option<&Expr> {
        match self {
            Bind::Lit(_) => None,
            Bind::Expr(expr, _) => Some(expr),
        }
    }
}

impl<T: Coerce + Clone> Bind<T> {
    /// The value in `env`, or `None` when the expression gives `null` or
    /// something that isn't a `T`.
    pub fn value(&self, env: &Env<'_>) -> Option<T> {
        match self {
            Bind::Lit(value) => Some(value.clone()),
            Bind::Expr(expr, _) => T::coerce(expr.eval(env)),
        }
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Bind<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if let Value::String(text) = &value {
            if let Some(literal) = text.strip_prefix("==") {
                let literal = Value::String(format!("={literal}"));
                return T::deserialize(literal).map(Bind::Lit).map_err(D::Error::custom);
            }
            if let Some(source) = text.strip_prefix('=') {
                let expr = Expr::parse(source).map_err(D::Error::custom)?;
                return Ok(Bind::Expr(Rc::new(expr), PhantomData));
            }
        }
        T::deserialize(value).map(Bind::Lit).map_err(D::Error::custom)
    }
}

impl<T: JsonSchema> JsonSchema for Bind<T> {
    fn schema_name() -> Cow<'static, str> {
        format!("Bind_{}", T::schema_name()).into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let literal = generator.subschema_for::<T>();
        json_schema!({
            "anyOf": [
                literal,
                {
                    "type": "string",
                    "pattern": "^=",
                    "description": "An expression: =payload.x, =state('audio').muted ? 'a' : 'b'"
                }
            ]
        })
    }
}

/// An expression's result as a property's type, as leniently as QML binds:
/// text takes any scalar, numbers take numeric text, flags take any value's
/// truthiness. `null` is `None` so the property keeps its default.
pub trait Coerce: Sized {
    fn coerce(value: Value) -> Option<Self>;
}

impl Coerce for String {
    fn coerce(value: Value) -> Option<Self> {
        (!value.is_null()).then(|| to_text(&value))
    }
}

impl Coerce for f32 {
    fn coerce(value: Value) -> Option<Self> {
        if value.is_null() {
            return None;
        }
        to_number(&value).map(|n| n as f32)
    }
}

impl Coerce for bool {
    fn coerce(value: Value) -> Option<Self> {
        Some(truthy(&value))
    }
}

impl Coerce for Value {
    fn coerce(value: Value) -> Option<Self> {
        Some(value)
    }
}

/// `Coerce` for the vocabulary enums: from their names.
macro_rules! coerce_by_name {
    ($($ty:ty),* $(,)?) => {
        $(impl $crate::declarative::bind::Coerce for $ty {
            fn coerce(value: serde_json::Value) -> Option<Self> {
                serde_json::from_value(value).ok()
            }
        })*
    };
}
pub(crate) use coerce_by_name;

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use super::*;

    fn env_eval<T: Coerce + Clone>(bind: &Bind<T>, payload: &Value) -> Option<T> {
        let local = Map::new();
        let none = |_: &str| None;
        let env = Env {
            payload,
            local: &local,
            vars: &[],
            state: &none,
            live: &none,
        };
        bind.value(&env)
    }

    #[test]
    fn literals_expressions_and_escapes() {
        let payload = json!({"n": 2, "name": "x"});
        let lit: Bind<f32> = serde_json::from_value(json!(3)).unwrap();
        assert_eq!(env_eval(&lit, &payload), Some(3.));
        let expr: Bind<f32> = serde_json::from_value(json!("=payload.n * 2")).unwrap();
        assert_eq!(env_eval(&expr, &payload), Some(4.));
        let text: Bind<String> = serde_json::from_value(json!("==not an expression")).unwrap();
        assert_eq!(env_eval(&text, &payload).as_deref(), Some("=not an expression"));
        let coerced: Bind<String> = serde_json::from_value(json!("=payload.n")).unwrap();
        assert_eq!(env_eval(&coerced, &payload).as_deref(), Some("2"));
        let missing: Bind<String> = serde_json::from_value(json!("=payload.nope")).unwrap();
        assert_eq!(env_eval(&missing, &payload), None);
    }

    #[test]
    fn a_wrong_literal_or_a_bad_expression_fails_to_load() {
        assert!(serde_json::from_value::<Bind<f32>>(json!("three")).is_err());
        let error = serde_json::from_value::<Bind<f32>>(json!("=1 +")).unwrap_err();
        assert!(error.to_string().contains("unexpected end"), "{error}");
    }
}
