//! JSON Schema type system for Pact.
//!
//! Provides a strongly-typed ADT representing a subset of JSON Schema 2020-12.

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::cmp::Ordering;

use crate::errors::ValidationError;
use crate::Value;

/// A JSON Schema type with full type safety.
#[derive(Debug, Clone, PartialEq)]
pub enum SchemaType {
    /// Null type
    Null,
    /// Boolean type
    Boolean,
    /// Integer type with optional constraints
    Integer {
        minimum: Option<i64>,
        maximum: Option<i64>,
    },
    /// Number type with optional constraints (includes integers)
    Number {
        minimum: Option<f64>,
        maximum: Option<f64>,
    },
    /// String type with optional constraints
    String {
        min_length: Option<u32>,
        max_length: Option<u32>,
        pattern: Option<String>,
    },
    /// Array type with item schema
    Array {
        items: Box<SchemaType>,
        min_items: Option<u32>,
        max_items: Option<u32>,
    },
    /// Object type with properties
    Object {
        properties: HashMap<String, SchemaType>,
        required: Vec<String>,
    },
    /// Recursive self-reference for recursive types (uses "$ref" in JSON)
    Ref,
    /// Enumeration of allowed string values
    Enum(Vec<String>),
}

impl Eq for SchemaType {}

// Convenience constructors
impl SchemaType {
    /// Create an unconstrained integer type.
    pub fn integer() -> Self {
        SchemaType::Integer { minimum: None, maximum: None }
    }

    /// Create an integer type with constraints.
    pub fn integer_with(minimum: Option<i64>, maximum: Option<i64>) -> Self {
        SchemaType::Integer { minimum, maximum }
    }

    /// Create an unconstrained number type.
    pub fn number() -> Self {
        SchemaType::Number { minimum: None, maximum: None }
    }

    /// Create a number type with constraints.
    pub fn number_with(minimum: Option<f64>, maximum: Option<f64>) -> Self {
        SchemaType::Number { minimum, maximum }
    }

    /// Create an unconstrained string type.
    pub fn string() -> Self {
        SchemaType::String { min_length: None, max_length: None, pattern: None }
    }

    /// Create a string type with constraints.
    pub fn string_with(min_length: Option<u32>, max_length: Option<u32>, pattern: Option<String>) -> Self {
        SchemaType::String { min_length, max_length, pattern }
    }

    /// Create an unconstrained array type.
    pub fn array(items: SchemaType) -> Self {
        SchemaType::Array { items: Box::new(items), min_items: None, max_items: None }
    }

    /// Create an array type with constraints.
    pub fn array_with(items: SchemaType, min_items: Option<u32>, max_items: Option<u32>) -> Self {
        SchemaType::Array { items: Box::new(items), min_items, max_items }
    }

    /// Create an object type with properties (no required fields).
    pub fn object(properties: HashMap<String, SchemaType>) -> Self {
        SchemaType::Object { properties, required: Vec::new() }
    }

    /// Create an object type with properties and required fields.
    pub fn object_with_required(properties: HashMap<String, SchemaType>, required: Vec<String>) -> Self {
        SchemaType::Object { properties, required }
    }

    /// Create an enum type with allowed string values.
    pub fn enum_of(values: Vec<String>) -> Self {
        SchemaType::Enum(values)
    }
}

// Validation implementation
impl SchemaType {
    /// Validate a JSON value against this schema.
    pub fn validate(&self, value: &Value) -> Result<(), ValidationError> {
        let inner = value.inner();
        match self {
            SchemaType::Null => {
                if inner.is_null() {
                    Ok(())
                } else {
                    Err(ValidationError::TypeMismatch {
                        expected: "null".to_string(),
                        found: value_type_name(inner),
                    })
                }
            }
            SchemaType::Boolean => {
                if inner.is_boolean() {
                    Ok(())
                } else {
                    Err(ValidationError::TypeMismatch {
                        expected: "boolean".to_string(),
                        found: value_type_name(inner),
                    })
                }
            }
            SchemaType::Integer { minimum, maximum } => {
                let n = inner.as_i64().ok_or_else(|| ValidationError::TypeMismatch {
                    expected: "integer".to_string(),
                    found: value_type_name(inner),
                })?;
                if let Some(min) = minimum {
                    if n < *min {
                        return Err(ValidationError::OutOfRange {
                            value: n.to_string(),
                            minimum: Some(min.to_string()),
                            maximum: maximum.map(|m| m.to_string()),
                        });
                    }
                }
                if let Some(max) = maximum {
                    if n > *max {
                        return Err(ValidationError::OutOfRange {
                            value: n.to_string(),
                            minimum: minimum.map(|m| m.to_string()),
                            maximum: Some(max.to_string()),
                        });
                    }
                }
                Ok(())
            }
            SchemaType::Number { minimum, maximum } => {
                let n = inner.as_f64().ok_or_else(|| ValidationError::TypeMismatch {
                    expected: "number".to_string(),
                    found: value_type_name(inner),
                })?;
                if let Some(min) = minimum {
                    if n < *min {
                        return Err(ValidationError::OutOfRange {
                            value: n.to_string(),
                            minimum: Some(min.to_string()),
                            maximum: maximum.map(|m| m.to_string()),
                        });
                    }
                }
                if let Some(max) = maximum {
                    if n > *max {
                        return Err(ValidationError::OutOfRange {
                            value: n.to_string(),
                            minimum: minimum.map(|m| m.to_string()),
                            maximum: Some(max.to_string()),
                        });
                    }
                }
                Ok(())
            }
            SchemaType::String { min_length, max_length, pattern } => {
                let s = inner.as_str().ok_or_else(|| ValidationError::TypeMismatch {
                    expected: "string".to_string(),
                    found: value_type_name(inner),
                })?;
                let len = s.len() as u32;
                if let Some(min) = min_length {
                    if len < *min {
                        return Err(ValidationError::StringLength {
                            length: len,
                            min_length: *min_length,
                            max_length: *max_length,
                        });
                    }
                }
                if let Some(max) = max_length {
                    if len > *max {
                        return Err(ValidationError::StringLength {
                            length: len,
                            min_length: *min_length,
                            max_length: *max_length,
                        });
                    }
                }
                if let Some(pat) = pattern {
                    let re = Regex::new(pat).map_err(|e| ValidationError::InvalidPattern {
                        pattern: pat.clone(),
                        error: e.to_string(),
                    })?;
                    if !re.is_match(s) {
                        return Err(ValidationError::PatternMismatch {
                            value: s.to_string(),
                            pattern: pat.clone(),
                        });
                    }
                }
                Ok(())
            }
            SchemaType::Array { items, min_items, max_items } => {
                let arr = inner.as_array().ok_or_else(|| ValidationError::TypeMismatch {
                    expected: "array".to_string(),
                    found: value_type_name(inner),
                })?;
                let len = arr.len() as u32;
                if let Some(min) = min_items {
                    if len < *min {
                        return Err(ValidationError::ArrayLength {
                            length: len,
                            min_items: *min_items,
                            max_items: *max_items,
                        });
                    }
                }
                if let Some(max) = max_items {
                    if len > *max {
                        return Err(ValidationError::ArrayLength {
                            length: len,
                            min_items: *min_items,
                            max_items: *max_items,
                        });
                    }
                }
                for (i, item) in arr.iter().enumerate() {
                    items.validate(&Value::from(item.clone())).map_err(|e| ValidationError::ArrayItem {
                        index: i,
                        error: Box::new(e),
                    })?;
                }
                Ok(())
            }
            SchemaType::Object { properties, required } => {
                let obj = inner.as_object().ok_or_else(|| ValidationError::TypeMismatch {
                    expected: "object".to_string(),
                    found: value_type_name(inner),
                })?;
                // All defined properties are required unless explicitly optional
                // Check explicitly required fields first
                for req in required {
                    if !obj.contains_key(req) {
                        return Err(ValidationError::TypeMismatch {
                            expected: format!("object with required field '{}'", req),
                            found: "object missing required field".to_string(),
                        });
                    }
                }
                // Check all defined properties are present
                for (key, _schema) in properties {
                    if !obj.contains_key(key) {
                        return Err(ValidationError::TypeMismatch {
                            expected: format!("object with field '{}'", key),
                            found: format!("object missing field '{}'", key),
                        });
                    }
                }
                // Validate property types
                for (key, schema) in properties {
                    if let Some(v) = obj.get(key) {
                        schema.validate(&Value::from(v.clone())).map_err(|e| ValidationError::ObjectProperty {
                            property: key.clone(),
                            error: Box::new(e),
                        })?;
                    }
                }
                Ok(())
            }
            SchemaType::Ref => {
                // Ref is resolved at a higher level; here we just accept any value
                Ok(())
            }
            SchemaType::Enum(allowed) => {
                let s = inner.as_str().ok_or_else(|| ValidationError::TypeMismatch {
                    expected: "string".to_string(),
                    found: value_type_name(inner),
                })?;
                if allowed.contains(&s.to_string()) {
                    Ok(())
                } else {
                    Err(ValidationError::EnumMismatch {
                        value: s.to_string(),
                        allowed: allowed.clone(),
                    })
                }
            }
        }
    }
}

/// Get a human-readable type name for a JSON value.
fn value_type_name(value: &JsonValue) -> String {
    match value {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(_) => "boolean".to_string(),
        JsonValue::Number(n) if n.is_i64() => "integer".to_string(),
        JsonValue::Number(_) => "number".to_string(),
        JsonValue::String(_) => "string".to_string(),
        JsonValue::Array(_) => "array".to_string(),
        JsonValue::Object(_) => "object".to_string(),
    }
}

// Subtyping implementation (PartialOrd)
impl PartialOrd for SchemaType {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        if self == other {
            return Some(Ordering::Equal);
        }

        // Integer <= Number
        if matches!(self, SchemaType::Integer { .. }) && matches!(other, SchemaType::Number { .. }) {
            return Some(Ordering::Less);
        }
        if matches!(self, SchemaType::Number { .. }) && matches!(other, SchemaType::Integer { .. }) {
            return Some(Ordering::Greater);
        }

        // Object subtyping: width and depth
        if let (SchemaType::Object { properties: props_a, .. }, SchemaType::Object { properties: props_b, .. }) = (self, other) {
            // Check if A is a subtype of B (A has all properties of B with compatible types)
            let a_subtypes_b = props_b.iter().all(|(key, schema_b)| {
                props_a.get(key).map_or(false, |schema_a| {
                    schema_a <= schema_b
                })
            });
            let b_subtypes_a = props_a.iter().all(|(key, schema_a)| {
                props_b.get(key).map_or(false, |schema_b| {
                    schema_b <= schema_a
                })
            });

            // Width subtyping: more properties = more specific (subtype)
            let a_has_more = props_a.len() > props_b.len();
            let b_has_more = props_b.len() > props_a.len();

            if a_subtypes_b && (a_has_more || props_a.len() == props_b.len()) {
                return Some(Ordering::Less);
            }
            if b_subtypes_a && (b_has_more || props_a.len() == props_b.len()) {
                return Some(Ordering::Greater);
            }
        }

        // Array subtyping: covariant on items
        if let (SchemaType::Array { items: items_a, .. }, SchemaType::Array { items: items_b, .. }) = (self, other) {
            return items_a.partial_cmp(items_b);
        }

        None
    }
}

// Serde serialization for JSON Schema format
impl Serialize for SchemaType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let value: JsonValue = self.clone().into();
        value.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SchemaType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = JsonValue::deserialize(deserializer)?;
        SchemaType::try_from(value).map_err(serde::de::Error::custom)
    }
}

// Conversion to JSON Schema format
impl From<SchemaType> for JsonValue {
    fn from(schema: SchemaType) -> Self {
        match schema {
            SchemaType::Null => serde_json::json!({"type": "null"}),
            SchemaType::Boolean => serde_json::json!({"type": "boolean"}),
            SchemaType::Integer { minimum, maximum } => {
                let mut obj = serde_json::json!({"type": "integer"});
                if let Some(min) = minimum {
                    obj["minimum"] = serde_json::json!(min);
                }
                if let Some(max) = maximum {
                    obj["maximum"] = serde_json::json!(max);
                }
                obj
            }
            SchemaType::Number { minimum, maximum } => {
                let mut obj = serde_json::json!({"type": "number"});
                if let Some(min) = minimum {
                    obj["minimum"] = serde_json::json!(min);
                }
                if let Some(max) = maximum {
                    obj["maximum"] = serde_json::json!(max);
                }
                obj
            }
            SchemaType::String { min_length, max_length, pattern } => {
                let mut obj = serde_json::json!({"type": "string"});
                if let Some(min) = min_length {
                    obj["minLength"] = serde_json::json!(min);
                }
                if let Some(max) = max_length {
                    obj["maxLength"] = serde_json::json!(max);
                }
                if let Some(pat) = pattern {
                    obj["pattern"] = serde_json::json!(pat);
                }
                obj
            }
            SchemaType::Array { items, min_items, max_items } => {
                let mut obj = serde_json::json!({
                    "type": "array",
                    "items": JsonValue::from(*items)
                });
                if let Some(min) = min_items {
                    obj["minItems"] = serde_json::json!(min);
                }
                if let Some(max) = max_items {
                    obj["maxItems"] = serde_json::json!(max);
                }
                obj
            }
            SchemaType::Object { properties, required } => {
                let props: serde_json::Map<String, JsonValue> = properties
                    .into_iter()
                    .map(|(k, v)| (k, JsonValue::from(v)))
                    .collect();
                let mut obj = serde_json::json!({
                    "type": "object",
                    "properties": props
                });
                if !required.is_empty() {
                    obj["required"] = serde_json::json!(required);
                }
                obj
            }
            SchemaType::Ref => serde_json::json!({"$ref": "#"}),
            SchemaType::Enum(values) => serde_json::json!({"enum": values}),
        }
    }
}

// Conversion from JSON Schema format
impl TryFrom<JsonValue> for SchemaType {
    type Error = String;

    fn try_from(value: JsonValue) -> Result<Self, Self::Error> {
        let obj = value.as_object().ok_or("Schema must be an object")?;

        // Check for $ref
        if obj.contains_key("$ref") {
            return Ok(SchemaType::Ref);
        }

        // Check for enum
        if let Some(enum_values) = obj.get("enum") {
            let arr = enum_values.as_array().ok_or("enum must be an array")?;
            let values: Result<Vec<String>, _> = arr
                .iter()
                .map(|v| v.as_str().map(|s| s.to_string()).ok_or("enum values must be strings"))
                .collect();
            return Ok(SchemaType::Enum(values?));
        }

        // Get type
        let type_str = obj.get("type")
            .and_then(|t| t.as_str())
            .ok_or("Schema must have a 'type' field")?;

        match type_str {
            "null" => Ok(SchemaType::Null),
            "boolean" => Ok(SchemaType::Boolean),
            "integer" => {
                let minimum = obj.get("minimum").and_then(|v| v.as_i64());
                let maximum = obj.get("maximum").and_then(|v| v.as_i64());
                Ok(SchemaType::Integer { minimum, maximum })
            }
            "number" => {
                let minimum = obj.get("minimum").and_then(|v| v.as_f64());
                let maximum = obj.get("maximum").and_then(|v| v.as_f64());
                Ok(SchemaType::Number { minimum, maximum })
            }
            "string" => {
                let min_length = obj.get("minLength").and_then(|v| v.as_u64()).map(|v| v as u32);
                let max_length = obj.get("maxLength").and_then(|v| v.as_u64()).map(|v| v as u32);
                let pattern = obj.get("pattern").and_then(|v| v.as_str()).map(|s| s.to_string());
                Ok(SchemaType::String { min_length, max_length, pattern })
            }
            "array" => {
                let items = obj.get("items")
                    .ok_or("Array schema must have 'items'")?
                    .clone();
                let items = SchemaType::try_from(items)?;
                let min_items = obj.get("minItems").and_then(|v| v.as_u64()).map(|v| v as u32);
                let max_items = obj.get("maxItems").and_then(|v| v.as_u64()).map(|v| v as u32);
                Ok(SchemaType::Array { items: Box::new(items), min_items, max_items })
            }
            "object" => {
                let props = obj.get("properties")
                    .and_then(|v| v.as_object())
                    .map(|m| {
                        m.iter()
                            .map(|(k, v)| SchemaType::try_from(v.clone()).map(|s| (k.clone(), s)))
                            .collect::<Result<HashMap<_, _>, _>>()
                    })
                    .transpose()?
                    .unwrap_or_default();
                let required = obj.get("required")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                Ok(SchemaType::Object { properties: props, required })
            }
            _ => Err(format!("Unknown type: {}", type_str)),
        }
    }
}

// HasSchema implementation for SchemaType
use crate::has_schema::{HasSchema, InferenceError};

impl HasSchema for SchemaType {
    /// Validate this schema against the meta-schema.
    /// Since SchemaType is strongly typed, it is always valid by construction.
    fn validate(&self, _schema: &SchemaType) -> Result<(), ValidationError> {
        // SchemaType is well-formed by construction (ADT guarantees validity)
        // In a full implementation, this could validate against the JSON Schema meta-schema
        Ok(())
    }

    /// Return the meta-schema (the schema of JSON Schemas).
    /// This describes the structure of valid Pact schemas.
    fn infer(&self) -> Result<SchemaType, InferenceError> {
        // The meta-schema for our subset of JSON Schema 2020-12
        // A schema is an object with optional fields: type, properties, items, etc.
        Ok(meta_schema())
    }
}

/// The meta-schema describing valid Pact schemas.
/// This is the schema of schemas - it describes what a valid SchemaType looks like in JSON form.
/// Requires "type" and "properties" fields for object schemas.
pub fn meta_schema() -> SchemaType {
    let mut properties = HashMap::new();
    
    // "type" field - required, one of the valid JSON Schema types
    properties.insert(
        "type".to_string(),
        SchemaType::Enum(vec![
            "null".to_string(),
            "boolean".to_string(),
            "integer".to_string(),
            "number".to_string(),
            "string".to_string(),
            "array".to_string(),
            "object".to_string(),
        ]),
    );
    
    // "properties" field - required for object schemas, maps field names to their schemas
    // This is recursive: each property value is itself a schema
    // We use an empty Object to accept any properties (each being a nested schema)
    properties.insert(
        "properties".to_string(),
        SchemaType::Object { 
            properties: HashMap::new(),
            required: Vec::new(),
        },
    );
    
    // "required" field - array of required property names
    properties.insert(
        "required".to_string(),
        SchemaType::Array {
            items: Box::new(SchemaType::string()),
            min_items: None,
            max_items: None,
        },
    );
    
    // Integer/Number constraints
    properties.insert("minimum".to_string(), SchemaType::Number { minimum: None, maximum: None });
    properties.insert("maximum".to_string(), SchemaType::Number { minimum: None, maximum: None });
    
    // String constraints
    properties.insert("minLength".to_string(), SchemaType::Integer { minimum: Some(0), maximum: None });
    properties.insert("maxLength".to_string(), SchemaType::Integer { minimum: Some(0), maximum: None });
    properties.insert("pattern".to_string(), SchemaType::String { min_length: None, max_length: None, pattern: None });
    
    // Array constraints
    properties.insert("minItems".to_string(), SchemaType::Integer { minimum: Some(0), maximum: None });
    properties.insert("maxItems".to_string(), SchemaType::Integer { minimum: Some(0), maximum: None });
    // "items" field for array schemas - itself a schema (recursive)
    properties.insert(
        "items".to_string(),
        SchemaType::Object { properties: HashMap::new(), required: Vec::new() }, // Simplified: accepts any schema object
    );
    
    // Special markers
    properties.insert("$ref".to_string(), SchemaType::String { min_length: None, max_length: None, pattern: None });
    
    // Enum - array of allowed string values
    properties.insert(
        "enum".to_string(),
        SchemaType::Array {
            items: Box::new(SchemaType::String { min_length: None, max_length: None, pattern: None }),
            min_items: Some(1),
            max_items: None,
        },
    );
    
    SchemaType::Object { properties, required: vec!["type".to_string()] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_validate_null() {
        assert!(SchemaType::Null.validate(&Value::from(json!(null))).is_ok());
        assert!(SchemaType::Null.validate(&Value::from(json!(42))).is_err());
    }

    #[test]
    fn test_validate_boolean() {
        assert!(SchemaType::Boolean.validate(&Value::from(json!(true))).is_ok());
        assert!(SchemaType::Boolean.validate(&Value::from(json!(false))).is_ok());
        assert!(SchemaType::Boolean.validate(&Value::from(json!(1))).is_err());
    }

    #[test]
    fn test_validate_integer() {
        let schema = SchemaType::integer_with(Some(0), Some(100));
        assert!(schema.validate(&Value::from(json!(50))).is_ok());
        assert!(schema.validate(&Value::from(json!(-1))).is_err());
        assert!(schema.validate(&Value::from(json!(101))).is_err());
    }

    #[test]
    fn test_validate_string_pattern() {
        let schema = SchemaType::string_with(None, None, Some(r"^\d{3}$".to_string()));
        assert!(schema.validate(&Value::from(json!("123"))).is_ok());
        assert!(schema.validate(&Value::from(json!("12"))).is_err());
        assert!(schema.validate(&Value::from(json!("1234"))).is_err());
    }

    #[test]
    fn test_validate_array() {
        let schema = SchemaType::array(SchemaType::integer());
        assert!(schema.validate(&Value::from(json!([1, 2, 3]))).is_ok());
        assert!(schema.validate(&Value::from(json!([1, "two", 3]))).is_err());
    }

    #[test]
    fn test_validate_object() {
        let mut props = HashMap::new();
        props.insert("name".to_string(), SchemaType::string());
        props.insert("age".to_string(), SchemaType::integer());
        let schema = SchemaType::object(props);

        assert!(schema.validate(&Value::from(json!({"name": "Alice", "age": 30}))).is_ok());
        assert!(schema.validate(&Value::from(json!({"name": "Alice"}))).is_err()); // Missing 'age' rejected
        assert!(schema.validate(&Value::from(json!({"name": 123, "age": 30}))).is_err()); // Wrong type
    }

    #[test]
    fn test_validate_enum() {
        let schema = SchemaType::enum_of(vec!["red".to_string(), "green".to_string(), "blue".to_string()]);
        assert!(schema.validate(&Value::from(json!("red"))).is_ok());
        assert!(schema.validate(&Value::from(json!("yellow"))).is_err());
    }

    #[test]
    fn test_subtyping_integer_number() {
        let int_schema = SchemaType::integer();
        let num_schema = SchemaType::number();
        assert!(int_schema < num_schema);
    }

    #[test]
    fn test_roundtrip_serialization() {
        let schema = SchemaType::integer_with(Some(0), Some(100));
        let json: JsonValue = schema.clone().into();
        let parsed: SchemaType = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, parsed);
    }
}
