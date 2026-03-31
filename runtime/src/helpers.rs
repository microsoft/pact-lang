//! Helper functions for the HADL interpreter.
//!
//! Small pure utilities shared across interpreter evaluation.

use serde_json::Value as JsonValue;
use syntax::*;

use crate::{Interpreter, InputProvider, InterpreterError};

/// Coerce a JSON value to `bool`.
/// Accepts: true/false, "true"/"false"/"yes"/"no", 0/1, null (false), empty string (false).
pub(crate) fn as_bool(val: &JsonValue) -> Result<bool, InterpreterError> {
    match val {
        JsonValue::Bool(b) => Ok(*b),
        JsonValue::Null => Ok(false),
        JsonValue::Number(n) => Ok(n.as_f64().map(|f| f != 0.0).unwrap_or(false)),
        JsonValue::String(s) => {
            let cleaned = s.trim().trim_matches('`').trim().to_lowercase();
            match cleaned.as_str() {
                "true" | "yes" | "1" => Ok(true),
                "false" | "no" | "0" | "" => Ok(false),
                _ => Err(InterpreterError::TypeMismatch(
                    format!("expected bool, got string \"{s}\"")
                )),
            }
        }
        other => Err(InterpreterError::TypeMismatch(
            format!("expected bool, got {other}")
        )),
    }
}

/// Infer a syntax::Type from a runtime JSON value (best-effort).
pub fn json_to_type(val: &JsonValue) -> Type {
    match val {
        JsonValue::Null => Type::Unit,
        JsonValue::Bool(_) => Type::Bool,
        JsonValue::Number(_) => Type::Size,
        JsonValue::String(_) => Type::String,
        JsonValue::Array(_) => Type::Schema,
        JsonValue::Object(_) => Type::Schema,
    }
}

/// Evaluate a numeric comparison between two expressions.
pub(crate) async fn cmp_op<I: InputProvider>(
    interp: &mut Interpreter<I>,
    l: &Expr,
    r: &Expr,
    op: fn(f64, f64) -> bool,
) -> Result<JsonValue, InterpreterError> {
    let lv = interp.eval(l).await?;
    let rv = interp.eval(r).await?;
    let ln = lv.as_f64().ok_or_else(|| InterpreterError::TypeMismatch("expected number".into()))?;
    let rn = rv.as_f64().ok_or_else(|| InterpreterError::TypeMismatch("expected number".into()))?;
    Ok(JsonValue::Bool(op(ln, rn)))
}
