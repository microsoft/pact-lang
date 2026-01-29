//! Concrete JSON values that flow between states in the runtime.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

use crate::errors::ValidationError;
use crate::schema::SchemaType;

/// A concrete JSON value that flows between states in the runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Value(serde_json::Value);

impl Value {
    /// Create a new Value from a serde_json::Value.
    pub fn new(inner: serde_json::Value) -> Self {
        Self(inner)
    }

    /// Get a reference to the inner serde_json::Value.
    pub fn inner(&self) -> &serde_json::Value {
        &self.0
    }

    /// Consume this Value and return the inner serde_json::Value.
    pub fn into_inner(self) -> serde_json::Value {
        self.0
    }

    /// Validate this value against a schema.
    pub fn validate(&self, schema: &SchemaType) -> Result<(), ValidationError> {
        schema.validate(self)
    }
}

// Convenience constructors
impl Value {
    /// Create a null value.
    pub fn null() -> Self {
        Self(serde_json::Value::Null)
    }

    /// Create a boolean value.
    pub fn bool(b: bool) -> Self {
        Self(serde_json::Value::Bool(b))
    }

    /// Create a string value.
    pub fn string(s: impl Into<String>) -> Self {
        Self(serde_json::Value::String(s.into()))
    }

    /// Create an integer value.
    pub fn integer(n: i64) -> Self {
        Self(serde_json::Value::Number(n.into()))
    }

    /// Create a floating-point number value.
    pub fn number(n: f64) -> Self {
        Self(serde_json::Number::from_f64(n)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null))
    }

    /// Create an array value.
    pub fn array(items: Vec<Value>) -> Self {
        Self(serde_json::Value::Array(
            items.into_iter().map(|v| v.0).collect()
        ))
    }

    /// Create an object value.
    pub fn object(properties: HashMap<String, Value>) -> Self {
        Self(serde_json::Value::Object(
            properties.into_iter().map(|(k, v)| (k, v.0)).collect()
        ))
    }
}

// From implementations for ergonomics
impl From<serde_json::Value> for Value {
    fn from(v: serde_json::Value) -> Self {
        Self(v)
    }
}

impl From<Value> for serde_json::Value {
    fn from(v: Value) -> Self {
        v.0
    }
}

impl From<()> for Value {
    fn from(_: ()) -> Self {
        Self::null()
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Self::bool(b)
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Self::string(s)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Self::string(s)
    }
}

impl From<i64> for Value {
    fn from(n: i64) -> Self {
        Self::integer(n)
    }
}

impl From<i32> for Value {
    fn from(n: i32) -> Self {
        Self::integer(n as i64)
    }
}

impl From<f64> for Value {
    fn from(n: f64) -> Self {
        Self::number(n)
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(v: Vec<T>) -> Self {
        Self::array(v.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Value>> From<HashMap<String, T>> for Value {
    fn from(m: HashMap<String, T>) -> Self {
        Self::object(m.into_iter().map(|(k, v)| (k, v.into())).collect())
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", serde_json::to_string_pretty(&self.0).unwrap_or_else(|_| self.0.to_string()))
    }
}

// HasSchema implementation for Value
use crate::has_schema::{HasSchema, InferenceError};

impl HasSchema for Value {
    fn validate(&self, schema: &SchemaType) -> Result<(), ValidationError> {
        schema.validate(self)
    }

    fn infer(&self) -> Result<SchemaType, InferenceError> {
        infer_schema_from_json(self.inner())
    }
}

/// Infer a SchemaType from a serde_json::Value.
fn infer_schema_from_json(value: &serde_json::Value) -> Result<SchemaType, InferenceError> {
    match value {
        serde_json::Value::Null => Ok(SchemaType::Null),
        serde_json::Value::Bool(_) => Ok(SchemaType::Boolean),
        serde_json::Value::Number(n) => {
            if n.is_i64() {
                Ok(SchemaType::Integer { minimum: None, maximum: None })
            } else {
                Ok(SchemaType::Number { minimum: None, maximum: None })
            }
        }
        serde_json::Value::String(_) => {
            Ok(SchemaType::String { min_length: None, max_length: None, pattern: None })
        }
        serde_json::Value::Array(arr) => {
            if arr.is_empty() {
                // Empty array: infer as array of any (use Null as placeholder)
                Ok(SchemaType::Array {
                    items: Box::new(SchemaType::Null),
                    min_items: None,
                    max_items: None,
                })
            } else {
                // Infer from first element
                let first_schema = infer_schema_from_json(&arr[0])?;
                // Check all elements have compatible schemas
                for item in arr.iter().skip(1) {
                    let item_schema = infer_schema_from_json(item)?;
                    if std::mem::discriminant(&first_schema) != std::mem::discriminant(&item_schema) {
                        return Err(InferenceError::HeterogeneousArray);
                    }
                }
                Ok(SchemaType::Array {
                    items: Box::new(first_schema),
                    min_items: None,
                    max_items: None,
                })
            }
        }
        serde_json::Value::Object(obj) => {
            let mut properties = HashMap::new();
            for (key, val) in obj {
                properties.insert(key.clone(), infer_schema_from_json(val)?);
            }
            Ok(SchemaType::Object { properties, required: Vec::new() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_constructors() {
        assert_eq!(Value::null().inner(), &serde_json::Value::Null);
        assert_eq!(Value::bool(true).inner(), &serde_json::Value::Bool(true));
        assert_eq!(Value::string("hello").inner(), &serde_json::Value::String("hello".to_string()));
        assert_eq!(Value::integer(42).inner(), &serde_json::json!(42));
    }

    #[test]
    fn test_from_impls() {
        let v: Value = "hello".into();
        assert_eq!(v, Value::string("hello"));

        let v: Value = 42i64.into();
        assert_eq!(v, Value::integer(42));

        let v: Value = true.into();
        assert_eq!(v, Value::bool(true));
    }

    #[test]
    fn test_validate() {
        let v = Value::string("hello");
        assert!(v.validate(&SchemaType::string()).is_ok());
        assert!(v.validate(&SchemaType::integer()).is_err());
    }

    #[test]
    fn test_roundtrip() {
        let original = serde_json::json!({"name": "Alice", "age": 30});
        let value = Value::new(original.clone());
        let back: serde_json::Value = value.into();
        assert_eq!(original, back);
    }

    #[test]
    fn test_infer_null() {
        let v = Value::null();
        let schema = v.infer().unwrap();
        assert_eq!(schema, SchemaType::Null);
    }

    #[test]
    fn test_infer_boolean() {
        let v = Value::bool(true);
        let schema = v.infer().unwrap();
        assert_eq!(schema, SchemaType::Boolean);
    }

    #[test]
    fn test_infer_integer() {
        let v = Value::integer(42);
        let schema = v.infer().unwrap();
        assert!(matches!(schema, SchemaType::Integer { .. }));
    }

    #[test]
    fn test_infer_number() {
        let v = Value::number(3.14);
        let schema = v.infer().unwrap();
        assert!(matches!(schema, SchemaType::Number { .. }));
    }

    #[test]
    fn test_infer_string() {
        let v = Value::string("hello");
        let schema = v.infer().unwrap();
        assert!(matches!(schema, SchemaType::String { .. }));
    }

    #[test]
    fn test_infer_array() {
        let v = Value::array(vec![Value::integer(1), Value::integer(2)]);
        let schema = v.infer().unwrap();
        assert!(matches!(schema, SchemaType::Array { .. }));
    }

    #[test]
    fn test_infer_object() {
        let mut props = HashMap::new();
        props.insert("name".to_string(), Value::string("Alice"));
        let v = Value::object(props);
        let schema = v.infer().unwrap();
        assert!(matches!(schema, SchemaType::Object { .. }));
    }

    #[test]
    fn test_infer_heterogeneous_array_fails() {
        let v = Value::new(serde_json::json!([1, "two", 3]));
        let result = v.infer();
        assert!(matches!(result, Err(InferenceError::HeterogeneousArray)));
    }
}
