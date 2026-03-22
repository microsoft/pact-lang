//! Embedded JavaScript engine backed by Boa.
//!
//! Provides a thin wrapper around `boa_engine::Context` for evaluating
//! JavaScript expressions inside HADL workflows.  The module is intentionally
//! free of any interpreter-specific types so it can be tested and evolved
//! independently.

use std::collections::HashMap;

use boa_engine::{
    js_string,
    object::builtins::JsArray,
    property::{Attribute, PropertyKey},
    JsObject, JsValue, Source,
};
use serde_json::Value as JsonValue;

// ---------------------------------------------------------------------------
// JsRuntime
// ---------------------------------------------------------------------------

/// Persistent JavaScript evaluation context.
pub struct JsRuntime {
    ctx: boa_engine::Context,
}

impl JsRuntime {
    /// Create a new runtime with a default Boa context.
    pub fn new() -> Self {
        Self {
            ctx: boa_engine::Context::default(),
        }
    }

    /// Inject every HADL variable into the JS global scope, evaluate `code`,
    /// and return the result as a `JsonValue`.
    ///
    /// Mutable variables are **not** written back here – call
    /// [`writeback_mutable`] afterwards.
    pub fn eval(
        &mut self,
        code: &str,
        env: &HashMap<String, (JsonValue, bool)>,
    ) -> Result<JsonValue, String> {
        // Sync HADL env vars into JS global scope
        for (name, (value, _)) in env {
            let js_val = json_to_js(value, &mut self.ctx)?;
            self.ctx
                .register_global_property(
                    js_string!(name.as_str()),
                    js_val,
                    Attribute::all(),
                )
                .map_err(|e| format!("Failed to set {name}: {e}"))?;
        }

        // Evaluate the JS expression
        let result = self
            .ctx
            .eval(Source::from_bytes(code))
            .map_err(|e| format!("js `{}`: {}", code, e))?;

        js_to_json(&result, &mut self.ctx)
    }

    /// Read back every *mutable* variable from the JS context and update the
    /// HADL environment in place.
    pub fn writeback_mutable(&mut self, env: &mut HashMap<String, (JsonValue, bool)>) {
        let mutable_vars: Vec<String> = env
            .iter()
            .filter(|(_, (_, mutable))| *mutable)
            .map(|(name, _)| name.clone())
            .collect();

        for name in mutable_vars {
            let js_val = self.ctx.eval(Source::from_bytes(&name));
            if let Ok(val) = js_val {
                if let Ok(json_val) = js_to_json(&val, &mut self.ctx) {
                    env.insert(name, (json_val, true));
                }
            }
        }
    }

    /// Execute raw JS code without environment injection or result conversion.
    /// Used for injecting constructor functions from type declarations.
    #[allow(dead_code)]
    pub fn exec(&mut self, code: &str) -> Result<(), String> {
        self.ctx
            .eval(Source::from_bytes(code))
            .map_err(|e| format!("js exec: {e}"))?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Conversion helpers
// ---------------------------------------------------------------------------

/// Convert a `serde_json::Value` to a Boa `JsValue`.
fn json_to_js(val: &JsonValue, ctx: &mut boa_engine::Context) -> Result<JsValue, String> {
    match val {
        JsonValue::Null => Ok(JsValue::null()),
        JsonValue::Bool(b) => Ok(JsValue::from(*b)),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(JsValue::from(i as f64))
            } else {
                Ok(JsValue::from(n.as_f64().unwrap_or(0.0)))
            }
        }
        JsonValue::String(s) => Ok(JsValue::from(js_string!(s.as_str()))),
        JsonValue::Array(arr) => {
            let js_arr = JsArray::new(ctx);
            for elem in arr {
                let js_elem = json_to_js(elem, ctx)?;
                js_arr
                    .push(js_elem, ctx)
                    .map_err(|e| format!("Failed to push array element: {e}"))?;
            }
            Ok(js_arr.into())
        }
        JsonValue::Object(obj) => {
            let js_obj = JsObject::with_null_proto();
            for (key, val) in obj {
                let js_val = json_to_js(val, ctx)?;
                js_obj
                    .set(
                        PropertyKey::from(js_string!(key.as_str())),
                        js_val,
                        false,
                        ctx,
                    )
                    .map_err(|e| format!("Failed to set property {key}: {e}"))?;
            }
            Ok(js_obj.into())
        }
    }
}

/// Convert a Boa `JsValue` to a `serde_json::Value`.
fn js_to_json(val: &JsValue, ctx: &mut boa_engine::Context) -> Result<JsonValue, String> {
    if val.is_null() || val.is_undefined() {
        Ok(JsonValue::Null)
    } else if let Some(b) = val.as_boolean() {
        Ok(JsonValue::Bool(b))
    } else if let Some(n) = val.as_number() {
        if n.is_nan() {
            Err("JavaScript returned NaN".into())
        } else if n.is_infinite() {
            Err("JavaScript returned Infinity".into())
        } else if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
            // Integer-valued float → store as integer for HADL Size compatibility
            Ok(JsonValue::Number((n as i64).into()))
        } else {
            Ok(JsonValue::Number(
                serde_json::Number::from_f64(n)
                    .ok_or_else(|| "Number conversion failed".to_string())?,
            ))
        }
    } else if let Some(s) = val.as_string() {
        Ok(JsonValue::String(s.to_std_string_escaped()))
    } else if val.is_callable() {
        Err("Cannot convert JavaScript function to HADL value".into())
    } else if val.is_symbol() {
        Err("Cannot convert JavaScript Symbol to HADL value".into())
    } else if val.is_object() {
        // Try to serialize via JSON.stringify
        let json_opt = val
            .to_json(ctx)
            .map_err(|e| format!("Failed to serialize JS value: {e}"))?;
        Ok(json_opt.unwrap_or(JsonValue::Null))
    } else {
        Ok(JsonValue::String(val.display().to_string()))
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_simple_expression() {
        let mut rt = JsRuntime::new();
        let env = HashMap::new();
        let result = rt.eval("2 + 3", &env).unwrap();
        assert_eq!(result, JsonValue::from(5));
    }

    #[test]
    fn eval_with_env_var() {
        let mut rt = JsRuntime::new();
        let mut env = HashMap::new();
        env.insert("x".to_string(), (JsonValue::from(10), false));
        let result = rt.eval("x + 5", &env).unwrap();
        assert_eq!(result, JsonValue::from(15));
    }

    #[test]
    fn eval_nan_error() {
        let mut rt = JsRuntime::new();
        let env = HashMap::new();
        let result = rt.eval("0/0", &env);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("NaN"));
    }

    #[test]
    fn eval_infinity_error() {
        let mut rt = JsRuntime::new();
        let env = HashMap::new();
        let result = rt.eval("1/0", &env);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Infinity"));
    }

    #[test]
    fn eval_syntax_error() {
        let mut rt = JsRuntime::new();
        let env = HashMap::new();
        let result = rt.eval("@@@", &env);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("@@@"));
    }

    #[test]
    fn eval_function_error() {
        let mut rt = JsRuntime::new();
        let env = HashMap::new();
        let result = rt.eval("(function(){})", &env);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("function"));
    }

    #[test]
    fn eval_symbol_error() {
        let mut rt = JsRuntime::new();
        let env = HashMap::new();
        let result = rt.eval("Symbol('s')", &env);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Symbol"));
    }

    #[test]
    fn writeback_mutable_var() {
        let mut rt = JsRuntime::new();
        let mut env = HashMap::new();
        env.insert("x".to_string(), (JsonValue::from(5), true));
        // Assign x=10 in JS
        let _ = rt.eval("x = 10", &env).unwrap();
        rt.writeback_mutable(&mut env);
        assert_eq!(env["x"].0, JsonValue::from(10));
    }

    #[test]
    fn writeback_immutable_unchanged() {
        let mut rt = JsRuntime::new();
        let mut env = HashMap::new();
        env.insert("x".to_string(), (JsonValue::from(5), false));
        // JS modifies x but it's immutable in HADL
        let _ = rt.eval("x = 99", &env).unwrap();
        rt.writeback_mutable(&mut env);
        // Immutable → not written back
        assert_eq!(env["x"].0, JsonValue::from(5));
    }

    #[test]
    fn persistent_context_across_evals() {
        let mut rt = JsRuntime::new();
        let env = HashMap::new();
        // First eval defines a variable
        let _ = rt.eval("var counter = 1", &env).unwrap();
        // Second eval increments it
        let result = rt.eval("counter += 1; counter", &env).unwrap();
        assert_eq!(result, JsonValue::from(2));
    }

    #[test]
    fn json_to_js_null() {
        let mut ctx = boa_engine::Context::default();
        let result = json_to_js(&JsonValue::Null, &mut ctx).unwrap();
        assert!(result.is_null());
    }

    #[test]
    fn json_to_js_object() {
        let mut rt = JsRuntime::new();
        let mut env = HashMap::new();
        let obj = serde_json::json!({"name": "Alice", "age": 30});
        env.insert("person".to_string(), (obj, false));
        let result = rt.eval("person.name", &env).unwrap();
        assert_eq!(result, JsonValue::String("Alice".into()));
    }

    #[test]
    fn json_to_js_array() {
        let mut rt = JsRuntime::new();
        let mut env = HashMap::new();
        let arr = serde_json::json!([10, 20, 30]);
        env.insert("arr".to_string(), (arr, false));
        let result = rt.eval("arr[1]", &env).unwrap();
        assert_eq!(result, JsonValue::from(20));
    }
}
