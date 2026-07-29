//! Diagnostic reporting for Pact using codespan-reporting.
//!
//! Provides beautiful rustc-style error messages for validation failures.

use codespan_reporting::diagnostic::{Diagnostic, Label};
use codespan_reporting::files::SimpleFiles;
use codespan_reporting::term;
use codespan_reporting::term::termcolor::{ColorChoice, StandardStream};

use super::ValidationError;

/// A diagnostic reporter for validation errors.
pub struct DiagnosticReporter {
    files: SimpleFiles<String, String>,
}

impl DiagnosticReporter {
    /// Create a new diagnostic reporter.
    pub fn new() -> Self {
        Self {
            files: SimpleFiles::new(),
        }
    }

    /// Add a source file to the reporter.
    pub fn add_file(&mut self, name: impl Into<String>, source: impl Into<String>) -> usize {
        self.files.add(name.into(), source.into())
    }

    /// Create a diagnostic from a validation error.
    pub fn create_diagnostic(
        &self,
        error: &ValidationError,
        input_file_id: usize,
        input_span: std::ops::Range<usize>,
        schema_file_id: Option<usize>,
        schema_span: Option<std::ops::Range<usize>>,
    ) -> Diagnostic<usize> {
        let mut diagnostic = Diagnostic::error()
            .with_message("JSON schema validation failed")
            .with_labels(vec![
                Label::primary(input_file_id, input_span)
                    .with_message(error.to_string()),
            ]);

        if let (Some(schema_id), Some(span)) = (schema_file_id, schema_span) {
            diagnostic = diagnostic.with_labels(vec![
                Label::primary(input_file_id, 0..0).with_message(error.to_string()),
                Label::secondary(schema_id, span).with_message("required by this schema rule"),
            ]);
        }

        diagnostic
    }

    /// Emit a diagnostic to stderr.
    pub fn emit(&self, diagnostic: &Diagnostic<usize>) -> Result<(), codespan_reporting::files::Error> {
        let writer = StandardStream::stderr(ColorChoice::Auto);
        let config = term::Config::default();
        term::emit(&mut writer.lock(), &config, &self.files, diagnostic)?;
        Ok(())
    }

    /// Create and emit a simple validation error diagnostic.
    pub fn emit_validation_error(
        &mut self,
        error: &ValidationError,
        input_name: &str,
        input_source: &str,
        input_span: std::ops::Range<usize>,
    ) -> Result<(), codespan_reporting::files::Error> {
        let file_id = self.add_file(input_name.to_string(), input_source.to_string());
        let diagnostic = self.create_diagnostic(error, file_id, input_span, None, None);
        self.emit(&diagnostic)
    }
}

impl Default for DiagnosticReporter {
    fn default() -> Self {
        Self::new()
    }
}

/// Helper to find byte offset in JSON string for a given path.
/// This is a simplified implementation - a full implementation would need
/// a proper JSON parser that tracks positions.
pub fn find_json_path_offset(json: &str, path: &[&str]) -> Option<std::ops::Range<usize>> {
    // Simple implementation: find the key in the JSON string
    // For a proper implementation, use a streaming JSON parser
    if path.is_empty() {
        return Some(0..json.len());
    }

    let key = path.last()?;
    let pattern = format!("\"{}\"", key);
    let start = json.find(&pattern)?;
    let colon_pos = json[start..].find(':')? + start;
    
    // Find the value after the colon
    let value_start = json[colon_pos + 1..].chars()
        .position(|c| !c.is_whitespace())
        .map(|p| colon_pos + 1 + p)?;
    
    // Find the end of the value (simplified)
    let remaining = &json[value_start..];
    let value_end = if remaining.starts_with('"') {
        // String value
        remaining[1..].find('"').map(|p| value_start + p + 2)?
    } else if remaining.starts_with('{') || remaining.starts_with('[') {
        // Object or array - find matching bracket
        value_start + find_matching_bracket(remaining)?
    } else {
        // Number, boolean, null
        remaining.find(|c: char| c == ',' || c == '}' || c == ']' || c.is_whitespace())
            .map(|p| value_start + p)
            .unwrap_or(json.len())
    };

    Some(value_start..value_end)
}

/// Find the position of a matching closing bracket.
fn find_matching_bracket(s: &str) -> Option<usize> {
    let open = s.chars().next()?;
    let close = match open {
        '{' => '}',
        '[' => ']',
        _ => return None,
    };

    let mut depth = 0;
    let mut in_string = false;
    let mut escape = false;

    for (i, c) in s.chars().enumerate() {
        if escape {
            escape = false;
            continue;
        }
        if c == '\\' && in_string {
            escape = true;
            continue;
        }
        if c == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_json_path_offset() {
        let json = r#"{"name": "Alice", "age": 30}"#;
        let range = find_json_path_offset(json, &["age"]);
        assert!(range.is_some());
        let range = range.unwrap();
        assert_eq!(&json[range], "30");
    }

    #[test]
    fn test_find_matching_bracket() {
        assert_eq!(find_matching_bracket("{\"a\": 1}"), Some(8));
        assert_eq!(find_matching_bracket("[1, 2, 3]"), Some(9));
        assert_eq!(find_matching_bracket("{\"a\": {\"b\": 2}}"), Some(15));
    }
}
