//! Schema validation tests for types crate.

use serde_json::json;
use types::{SchemaType, Value};

mod validation {
    use super::*;

    // ==================== Null ====================

    #[test]
    fn null_validates_null() {
        let schema = SchemaType::Null;
        let value = Value::null();
        assert!(value.validate(&schema).is_ok());
    }

    #[test]
    fn null_rejects_other_types() {
        let schema = SchemaType::Null;
        assert!(Value::bool(true).validate(&schema).is_err());
        assert!(Value::integer(42).validate(&schema).is_err());
        assert!(Value::string("hello").validate(&schema).is_err());
    }

    // ==================== Boolean ====================

    #[test]
    fn boolean_validates_true_and_false() {
        let schema = SchemaType::Boolean;
        assert!(Value::bool(true).validate(&schema).is_ok());
        assert!(Value::bool(false).validate(&schema).is_ok());
    }

    #[test]
    fn boolean_rejects_other_types() {
        let schema = SchemaType::Boolean;
        assert!(Value::null().validate(&schema).is_err());
        assert!(Value::integer(1).validate(&schema).is_err());
        assert!(Value::string("true").validate(&schema).is_err());
    }

    // ==================== Integer ====================

    #[test]
    fn integer_validates_integers() {
        let schema = SchemaType::integer();
        assert!(Value::integer(0).validate(&schema).is_ok());
        assert!(Value::integer(42).validate(&schema).is_ok());
        assert!(Value::integer(-100).validate(&schema).is_ok());
    }

    #[test]
    fn integer_rejects_floats() {
        let schema = SchemaType::integer();
        assert!(Value::number(3.14).validate(&schema).is_err());
    }

    #[test]
    fn integer_with_minimum() {
        let schema = SchemaType::integer_with(Some(10), None);
        assert!(Value::integer(10).validate(&schema).is_ok());
        assert!(Value::integer(100).validate(&schema).is_ok());
        assert!(Value::integer(9).validate(&schema).is_err());
        assert!(Value::integer(-5).validate(&schema).is_err());
    }

    #[test]
    fn integer_with_maximum() {
        let schema = SchemaType::integer_with(None, Some(100));
        assert!(Value::integer(100).validate(&schema).is_ok());
        assert!(Value::integer(0).validate(&schema).is_ok());
        assert!(Value::integer(101).validate(&schema).is_err());
    }

    #[test]
    fn integer_with_range() {
        let schema = SchemaType::integer_with(Some(1), Some(10));
        assert!(Value::integer(1).validate(&schema).is_ok());
        assert!(Value::integer(5).validate(&schema).is_ok());
        assert!(Value::integer(10).validate(&schema).is_ok());
        assert!(Value::integer(0).validate(&schema).is_err());
        assert!(Value::integer(11).validate(&schema).is_err());
    }

    // ==================== Number ====================

    #[test]
    fn number_validates_floats_and_integers() {
        let schema = SchemaType::number();
        assert!(Value::number(3.14).validate(&schema).is_ok());
        assert!(Value::integer(42).validate(&schema).is_ok());
    }

    #[test]
    fn number_with_range() {
        let schema = SchemaType::number_with(Some(0.0), Some(1.0));
        assert!(Value::number(0.0).validate(&schema).is_ok());
        assert!(Value::number(0.5).validate(&schema).is_ok());
        assert!(Value::number(1.0).validate(&schema).is_ok());
        assert!(Value::number(-0.1).validate(&schema).is_err());
        assert!(Value::number(1.1).validate(&schema).is_err());
    }

    // ==================== String ====================

    #[test]
    fn string_validates_strings() {
        let schema = SchemaType::string();
        assert!(Value::string("").validate(&schema).is_ok());
        assert!(Value::string("hello").validate(&schema).is_ok());
        assert!(Value::string("hello world").validate(&schema).is_ok());
    }

    #[test]
    fn string_rejects_other_types() {
        let schema = SchemaType::string();
        assert!(Value::null().validate(&schema).is_err());
        assert!(Value::bool(true).validate(&schema).is_err());
        assert!(Value::integer(42).validate(&schema).is_err());
    }

    #[test]
    fn string_with_min_length() {
        let schema = SchemaType::String {
            min_length: Some(3),
            max_length: None,
            pattern: None,
        };
        assert!(Value::string("abc").validate(&schema).is_ok());
        assert!(Value::string("hello").validate(&schema).is_ok());
        assert!(Value::string("ab").validate(&schema).is_err());
        assert!(Value::string("").validate(&schema).is_err());
    }

    #[test]
    fn string_with_max_length() {
        let schema = SchemaType::String {
            min_length: None,
            max_length: Some(5),
            pattern: None,
        };
        assert!(Value::string("").validate(&schema).is_ok());
        assert!(Value::string("hello").validate(&schema).is_ok());
        assert!(Value::string("hello!").validate(&schema).is_err());
    }

    #[test]
    fn string_with_pattern() {
        let schema = SchemaType::String {
            min_length: None,
            max_length: None,
            pattern: Some(r"^\d{3}-\d{4}$".to_string()),
        };
        assert!(Value::string("123-4567").validate(&schema).is_ok());
        assert!(Value::string("abc-defg").validate(&schema).is_err());
        assert!(Value::string("1234567").validate(&schema).is_err());
    }

    #[test]
    fn string_with_invalid_pattern() {
        let schema = SchemaType::String {
            min_length: None,
            max_length: None,
            pattern: Some(r"[invalid".to_string()),
        };
        // Should return an InvalidPattern error
        let result = Value::string("test").validate(&schema);
        assert!(result.is_err());
    }

    // ==================== Array ====================

    #[test]
    fn array_validates_empty() {
        let schema = SchemaType::array(SchemaType::integer());
        let value = Value::new(json!([]));
        assert!(value.validate(&schema).is_ok());
    }

    #[test]
    fn array_validates_items() {
        let schema = SchemaType::array(SchemaType::integer());
        let value = Value::new(json!([1, 2, 3]));
        assert!(value.validate(&schema).is_ok());
    }

    #[test]
    fn array_rejects_invalid_items() {
        let schema = SchemaType::array(SchemaType::integer());
        let value = Value::new(json!([1, "two", 3]));
        assert!(value.validate(&schema).is_err());
    }

    #[test]
    fn array_with_min_items() {
        let schema = SchemaType::Array {
            items: Box::new(SchemaType::integer()),
            min_items: Some(2),
            max_items: None,
        };
        assert!(Value::new(json!([1, 2])).validate(&schema).is_ok());
        assert!(Value::new(json!([1, 2, 3])).validate(&schema).is_ok());
        assert!(Value::new(json!([1])).validate(&schema).is_err());
        assert!(Value::new(json!([])).validate(&schema).is_err());
    }

    #[test]
    fn array_with_max_items() {
        let schema = SchemaType::Array {
            items: Box::new(SchemaType::integer()),
            min_items: None,
            max_items: Some(3),
        };
        assert!(Value::new(json!([])).validate(&schema).is_ok());
        assert!(Value::new(json!([1, 2, 3])).validate(&schema).is_ok());
        assert!(Value::new(json!([1, 2, 3, 4])).validate(&schema).is_err());
    }

    // ==================== Object ====================

    #[test]
    fn object_validates_empty() {
        let schema = SchemaType::object(std::collections::HashMap::new());
        let value = Value::new(json!({}));
        assert!(value.validate(&schema).is_ok());
    }

    #[test]
    fn object_validates_properties() {
        let mut props = std::collections::HashMap::new();
        props.insert("name".to_string(), SchemaType::string());
        props.insert("age".to_string(), SchemaType::integer());
        let schema = SchemaType::object(props);

        let value = Value::new(json!({"name": "Alice", "age": 30}));
        assert!(value.validate(&schema).is_ok());
    }

    #[test]
    fn object_rejects_invalid_property_type() {
        let mut props = std::collections::HashMap::new();
        props.insert("age".to_string(), SchemaType::integer());
        let schema = SchemaType::object(props);

        let value = Value::new(json!({"age": "thirty"}));
        assert!(value.validate(&schema).is_err());
    }

    #[test]
    fn object_allows_extra_properties() {
        let mut props = std::collections::HashMap::new();
        props.insert("name".to_string(), SchemaType::string());
        let schema = SchemaType::object(props);

        // Extra properties are allowed
        let value = Value::new(json!({"name": "Alice", "extra": 123}));
        assert!(value.validate(&schema).is_ok());
    }

    #[test]
    fn object_rejects_missing_properties() {
        let mut props = std::collections::HashMap::new();
        props.insert("name".to_string(), SchemaType::string());
        props.insert("age".to_string(), SchemaType::integer());
        let schema = SchemaType::object(props);

        // All defined properties are required — missing 'age' is rejected
        let value = Value::new(json!({"name": "Alice"}));
        assert!(value.validate(&schema).is_err());

        // Complete object passes
        let full = Value::new(json!({"name": "Alice", "age": 30}));
        assert!(full.validate(&schema).is_ok());
    }

    // ==================== Enum ====================

    #[test]
    fn enum_validates_allowed_values() {
        let schema = SchemaType::Enum(vec!["red".to_string(), "green".to_string(), "blue".to_string()]);
        assert!(Value::string("red").validate(&schema).is_ok());
        assert!(Value::string("green").validate(&schema).is_ok());
        assert!(Value::string("blue").validate(&schema).is_ok());
    }

    #[test]
    fn enum_rejects_disallowed_values() {
        let schema = SchemaType::Enum(vec!["red".to_string(), "green".to_string(), "blue".to_string()]);
        assert!(Value::string("yellow").validate(&schema).is_err());
        assert!(Value::string("RED").validate(&schema).is_err()); // case sensitive
    }

    #[test]
    fn enum_rejects_non_strings() {
        let schema = SchemaType::Enum(vec!["1".to_string(), "2".to_string()]);
        assert!(Value::integer(1).validate(&schema).is_err());
    }

    // ==================== Nested Structures ====================

    #[test]
    fn nested_array_of_objects() {
        let mut person_props = std::collections::HashMap::new();
        person_props.insert("name".to_string(), SchemaType::string());
        let person_schema = SchemaType::object(person_props);
        let schema = SchemaType::array(person_schema);

        let value = Value::new(json!([
            {"name": "Alice"},
            {"name": "Bob"}
        ]));
        assert!(value.validate(&schema).is_ok());

        let invalid = Value::new(json!([
            {"name": "Alice"},
            {"name": 123}
        ]));
        assert!(invalid.validate(&schema).is_err());
    }

    #[test]
    fn nested_object_with_array() {
        let mut props = std::collections::HashMap::new();
        props.insert("tags".to_string(), SchemaType::array(SchemaType::string()));
        let schema = SchemaType::object(props);

        let value = Value::new(json!({"tags": ["rust", "testing"]}));
        assert!(value.validate(&schema).is_ok());

        let invalid = Value::new(json!({"tags": ["rust", 123]}));
        assert!(invalid.validate(&schema).is_err());
    }
}
