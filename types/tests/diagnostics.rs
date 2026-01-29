//! Tests for diagnostics module: find_json_path_offset and DiagnosticReporter.

use types::errors::diagnostics::{find_json_path_offset, DiagnosticReporter};
use types::errors::ValidationError;

mod find_offset {
    use super::*;

    #[test]
    fn simple_key() {
        let json = r#"{"name": "Alice"}"#;
        let path = &["name"];
        let range = find_json_path_offset(json, path);
        assert!(range.is_some(), "Should find 'name' key");
        let range = range.unwrap();
        assert!(range.end <= json.len(), "Range should be within string bounds");
    }

    #[test]
    fn nested_key() {
        let json = r#"{"user": {"name": "Alice"}}"#;
        // The function only looks at the last path component
        let path = &["user", "name"];
        let range = find_json_path_offset(json, path);
        assert!(range.is_some(), "Should find nested key");
    }

    #[test]
    fn missing_key() {
        let json = r#"{"name": "Alice"}"#;
        let path = &["nonexistent"];
        let range = find_json_path_offset(json, path);
        assert!(range.is_none(), "Should not find nonexistent key");
    }

    #[test]
    fn empty_path() {
        let json = r#"{"x": 1}"#;
        let path: &[&str] = &[];
        let range = find_json_path_offset(json, path);
        assert!(range.is_some(), "Empty path should return full document range");
        let range = range.unwrap();
        assert_eq!(range, 0..json.len());
    }

    #[test]
    fn deeply_nested() {
        let json = r#"{"a": {"b": {"c": {"d": "deep"}}}}"#;
        let path = &["a", "b", "c", "d"];
        let range = find_json_path_offset(json, path);
        assert!(range.is_some(), "Should find deeply nested path");
    }
}

mod diagnostic_reporter {
    use super::*;

    #[test]
    fn create_reporter() {
        let reporter = DiagnosticReporter::new();
        // Reporter should be created successfully
        let _ = reporter;
    }

    #[test]
    fn add_file() {
        let mut reporter = DiagnosticReporter::new();
        let file_id = reporter.add_file("test.json", r#"{"value": 42}"#);
        assert_eq!(file_id, 0, "First file should have ID 0");
        
        let file_id2 = reporter.add_file("schema.json", r#"{"type": "string"}"#);
        assert_eq!(file_id2, 1, "Second file should have ID 1");
    }

    #[test]
    fn create_diagnostic() {
        let mut reporter = DiagnosticReporter::new();
        let file_id = reporter.add_file("test.json", r#"{"value": 42}"#);
        
        let error = ValidationError::TypeMismatch {
            expected: "string".to_string(),
            found: "number".to_string(),
        };
        
        let diagnostic = reporter.create_diagnostic(&error, file_id, 10..12, None, None);
        
        // Check diagnostic was created with expected message
        assert!(diagnostic.message.contains("validation failed"));
    }

    #[test]
    fn create_diagnostic_with_schema() {
        let mut reporter = DiagnosticReporter::new();
        let input_id = reporter.add_file("input.json", r#"{"value": 42}"#);
        let schema_id = reporter.add_file("schema.json", r#"{"type": "string"}"#);
        
        let error = ValidationError::TypeMismatch {
            expected: "string".to_string(),
            found: "number".to_string(),
        };
        
        let diagnostic = reporter.create_diagnostic(
            &error, 
            input_id, 
            10..12, 
            Some(schema_id), 
            Some(9..17),
        );
        
        // Should have labels for both input and schema
        assert!(diagnostic.labels.len() >= 1);
    }
}

