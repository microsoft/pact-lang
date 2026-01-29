//! Schema conversion tests (TryFrom/Into) for types crate.

use serde_json::json;
use std::collections::HashMap;
use std::convert::TryFrom;
use types::SchemaType;

mod try_from_value {
    use super::*;

    #[test]
    fn parse_null_schema() {
        let json = json!({"type": "null"});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::Null);
    }

    #[test]
    fn parse_boolean_schema() {
        let json = json!({"type": "boolean"});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::Boolean);
    }

    #[test]
    fn parse_integer_schema() {
        let json = json!({"type": "integer"});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::integer());
    }

    #[test]
    fn parse_integer_with_constraints() {
        let json = json!({"type": "integer", "minimum": 0, "maximum": 100});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::integer_with(Some(0), Some(100)));
    }

    #[test]
    fn parse_number_schema() {
        let json = json!({"type": "number"});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::number());
    }

    #[test]
    fn parse_number_with_constraints() {
        let json = json!({"type": "number", "minimum": 0.0, "maximum": 1.0});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::number_with(Some(0.0), Some(1.0)));
    }

    #[test]
    fn parse_string_schema() {
        let json = json!({"type": "string"});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::string());
    }

    #[test]
    fn parse_string_with_constraints() {
        let json = json!({
            "type": "string",
            "minLength": 1,
            "maxLength": 100,
            "pattern": "^[a-z]+$"
        });
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::String {
            min_length: Some(1),
            max_length: Some(100),
            pattern: Some("^[a-z]+$".to_string()),
        });
    }

    #[test]
    fn parse_array_schema() {
        let json = json!({
            "type": "array",
            "items": {"type": "string"}
        });
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::array(SchemaType::string()));
    }

    #[test]
    fn parse_array_with_constraints() {
        let json = json!({
            "type": "array",
            "items": {"type": "integer"},
            "minItems": 1,
            "maxItems": 10
        });
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::Array {
            items: Box::new(SchemaType::integer()),
            min_items: Some(1),
            max_items: Some(10),
        });
    }

    #[test]
    fn parse_object_schema() {
        let json = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "age": {"type": "integer"}
            }
        });
        let schema = SchemaType::try_from(json).unwrap();
        
        let mut expected_props = HashMap::new();
        expected_props.insert("name".to_string(), SchemaType::string());
        expected_props.insert("age".to_string(), SchemaType::integer());
        assert_eq!(schema, SchemaType::object(expected_props));
    }

    #[test]
    fn parse_empty_object_schema() {
        let json = json!({"type": "object"});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::object(HashMap::new()));
    }

    #[test]
    fn parse_enum_schema() {
        let json = json!({"enum": ["red", "green", "blue"]});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::Enum(vec![
            "red".to_string(),
            "green".to_string(),
            "blue".to_string()
        ]));
    }

    #[test]
    fn parse_ref_schema() {
        let json = json!({"$ref": "#"});
        let schema = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, SchemaType::Ref);
    }

    #[test]
    fn parse_invalid_type() {
        let json = json!({"type": "unknown"});
        let result = SchemaType::try_from(json);
        assert!(result.is_err());
    }

    #[test]
    fn parse_missing_type() {
        let json = json!({"description": "no type field"});
        let result = SchemaType::try_from(json);
        assert!(result.is_err());
    }
}

mod into_value {
    use super::*;

    #[test]
    fn null_to_json() {
        let schema = SchemaType::Null;
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({"type": "null"}));
    }

    #[test]
    fn boolean_to_json() {
        let schema = SchemaType::Boolean;
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({"type": "boolean"}));
    }

    #[test]
    fn integer_to_json() {
        let schema = SchemaType::integer();
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({"type": "integer"}));
    }

    #[test]
    fn integer_with_constraints_to_json() {
        let schema = SchemaType::integer_with(Some(0), Some(100));
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({"type": "integer", "minimum": 0, "maximum": 100}));
    }

    #[test]
    fn string_to_json() {
        let schema = SchemaType::string();
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({"type": "string"}));
    }

    #[test]
    fn string_with_constraints_to_json() {
        let schema = SchemaType::String {
            min_length: Some(1),
            max_length: Some(100),
            pattern: Some("^[a-z]+$".to_string()),
        };
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({
            "type": "string",
            "minLength": 1,
            "maxLength": 100,
            "pattern": "^[a-z]+$"
        }));
    }

    #[test]
    fn array_to_json() {
        let schema = SchemaType::array(SchemaType::integer());
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({
            "type": "array",
            "items": {"type": "integer"}
        }));
    }

    #[test]
    fn object_to_json() {
        let mut props = HashMap::new();
        props.insert("name".to_string(), SchemaType::string());
        let schema = SchemaType::object(props);
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"}
            }
        }));
    }

    #[test]
    fn enum_to_json() {
        let schema = SchemaType::Enum(vec!["a".to_string(), "b".to_string()]);
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({"enum": ["a", "b"]}));
    }

    #[test]
    fn ref_to_json() {
        let schema = SchemaType::Ref;
        let json: serde_json::Value = schema.into();
        assert_eq!(json, json!({"$ref": "#"}));
    }
}

mod roundtrip {
    use super::*;

    fn roundtrip(schema: SchemaType) {
        let json: serde_json::Value = schema.clone().into();
        let parsed = SchemaType::try_from(json).unwrap();
        assert_eq!(schema, parsed);
    }

    #[test]
    fn roundtrip_null() {
        roundtrip(SchemaType::Null);
    }

    #[test]
    fn roundtrip_boolean() {
        roundtrip(SchemaType::Boolean);
    }

    #[test]
    fn roundtrip_integer() {
        roundtrip(SchemaType::integer());
        roundtrip(SchemaType::integer_with(Some(0), Some(100)));
        roundtrip(SchemaType::integer_with(Some(-50), None));
        roundtrip(SchemaType::integer_with(None, Some(50)));
    }

    #[test]
    fn roundtrip_number() {
        roundtrip(SchemaType::number());
        roundtrip(SchemaType::number_with(Some(0.0), Some(1.0)));
    }

    #[test]
    fn roundtrip_string() {
        roundtrip(SchemaType::string());
        roundtrip(SchemaType::String {
            min_length: Some(1),
            max_length: Some(100),
            pattern: None,
        });
        roundtrip(SchemaType::String {
            min_length: None,
            max_length: None,
            pattern: Some("^test$".to_string()),
        });
    }

    #[test]
    fn roundtrip_array() {
        roundtrip(SchemaType::array(SchemaType::string()));
        roundtrip(SchemaType::Array {
            items: Box::new(SchemaType::integer()),
            min_items: Some(1),
            max_items: Some(10),
        });
    }

    #[test]
    fn roundtrip_object() {
        roundtrip(SchemaType::object(HashMap::new()));
        
        let mut props = HashMap::new();
        props.insert("name".to_string(), SchemaType::string());
        props.insert("age".to_string(), SchemaType::integer());
        roundtrip(SchemaType::object(props));
    }

    #[test]
    fn roundtrip_enum() {
        roundtrip(SchemaType::Enum(vec!["a".to_string(), "b".to_string()]));
    }

    #[test]
    fn roundtrip_ref() {
        roundtrip(SchemaType::Ref);
    }
}
