//! String interpolation for Pact prompt templates.
//!
//! Replaces `{name}` patterns with values from a variable environment.

use serde_json::Value as JsonValue;
use std::collections::HashMap;

/// Trait for looking up variables by name.
///
/// Implemented for `HashMap<String, (JsonValue, bool)>` (legacy) and
/// `environment::Environment` (new unified store).
pub trait VarLookup {
    fn get_var(&self, name: &str) -> Option<(&JsonValue, bool)>;
}

impl VarLookup for HashMap<String, (JsonValue, bool)> {
    fn get_var(&self, name: &str) -> Option<(&JsonValue, bool)> {
        self.get(name).map(|(v, m)| (v, *m))
    }
}

/// Replace `{name}` patterns in a string with values from the environment.
pub fn interpolate(s: &str, env: &impl VarLookup) -> String {
    interpolate_tracking(s, env).0
}

/// Interpolate and also return the list of referenced variable names.
pub fn interpolate_tracking(
    s: &str,
    env: &impl VarLookup,
) -> (String, Vec<String>) {
    let mut result = String::new();
    let mut referenced = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            let mut var_name = String::new();
            for c in chars.by_ref() {
                if c == '}' {
                    break;
                }
                var_name.push(c);
            }
            referenced.push(var_name.clone());
            if let Some((val, _)) = env.get_var(&var_name) {
                match val {
                    JsonValue::String(s) => result.push_str(s),
                    other => result.push_str(&other.to_string()),
                }
            } else {
                result.push('{');
                result.push_str(&var_name);
                result.push('}');
            }
        } else {
            result.push(ch);
        }
    }
    (result, referenced)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_with(entries: &[(&str, JsonValue)]) -> HashMap<String, (JsonValue, bool)> {
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), (v.clone(), false)))
            .collect()
    }

    #[test]
    fn no_interpolation() {
        let env = env_with(&[]);
        assert_eq!(interpolate("hello world", &env), "hello world");
    }

    #[test]
    fn single_variable() {
        let env = env_with(&[("name", JsonValue::String("Alice".into()))]);
        assert_eq!(interpolate("Hello {name}!", &env), "Hello Alice!");
    }

    #[test]
    fn multiple_variables() {
        let env = env_with(&[
            ("first", JsonValue::String("Alice".into())),
            ("last", JsonValue::String("Smith".into())),
        ]);
        assert_eq!(
            interpolate("{first} {last}", &env),
            "Alice Smith"
        );
    }

    #[test]
    fn missing_variable_kept_verbatim() {
        let env = env_with(&[]);
        assert_eq!(interpolate("Hi {unknown}!", &env), "Hi {unknown}!");
    }

    #[test]
    fn numeric_value() {
        let env = env_with(&[("count", serde_json::json!(42))]);
        assert_eq!(interpolate("Items: {count}", &env), "Items: 42");
    }

    #[test]
    fn boolean_value() {
        let env = env_with(&[("flag", serde_json::json!(true))]);
        assert_eq!(interpolate("Flag: {flag}", &env), "Flag: true");
    }

    #[test]
    fn tracking_returns_referenced_vars() {
        let env = env_with(&[
            ("a", JsonValue::String("1".into())),
            ("b", JsonValue::String("2".into())),
        ]);
        let (result, refs) = interpolate_tracking("{a} and {b} and {missing}", &env);
        assert_eq!(result, "1 and 2 and {missing}");
        assert_eq!(refs, vec!["a", "b", "missing"]);
    }

    #[test]
    fn empty_string() {
        let env = env_with(&[]);
        assert_eq!(interpolate("", &env), "");
    }

    #[test]
    fn no_braces() {
        let env = env_with(&[("x", JsonValue::String("val".into()))]);
        assert_eq!(interpolate("plain text", &env), "plain text");
    }

    #[test]
    fn adjacent_variables() {
        let env = env_with(&[
            ("a", JsonValue::String("X".into())),
            ("b", JsonValue::String("Y".into())),
        ]);
        assert_eq!(interpolate("{a}{b}", &env), "XY");
    }

    #[test]
    fn json_object_value() {
        let env = env_with(&[("obj", serde_json::json!({"key": "val"}))]);
        let result = interpolate("Data: {obj}", &env);
        assert!(result.starts_with("Data: "));
        assert!(result.contains("key"));
    }
}
