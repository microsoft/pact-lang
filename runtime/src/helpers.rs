//! Helper functions for the HADL interpreter.
//!
//! Small pure utilities shared across interpreter evaluation.

use serde_json::Value as JsonValue;
use syntax::*;

use crate::{Interpreter, InputProvider, InterpreterError};

/// Coerce a JSON value to `bool`, or error.
pub(crate) fn as_bool(val: &JsonValue) -> Result<bool, InterpreterError> {
    val.as_bool().ok_or_else(|| InterpreterError::TypeMismatch(
        format!("expected bool, got {val}")
    ))
}

/// Infer a syntax::Type from a runtime JSON value (best-effort).
pub fn json_to_type(val: &JsonValue) -> Type {
    match val {
        JsonValue::Null => Type::Unit,
        JsonValue::Bool(_) => Type::Bool,
        JsonValue::Number(_) => Type::Size,
        JsonValue::String(_) => Type::String,
        JsonValue::Array(items) => {
            let inner = items.first().map(json_to_type).unwrap_or(Type::String);
            Type::Array(Box::new(inner))
        }
        JsonValue::Object(map) => {
            let fields = map.iter().map(|(k, v)| {
                Field {
                    name: Ident { name: k.clone(), span: Span::dummy() },
                    ty: json_to_type(v),
                }
            }).collect();
            Type::Record(fields)
        }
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

/// Map an [`lvalue::LvalueError`] to the appropriate [`InterpreterError`].
pub(crate) fn lvalue_err_to_interp(e: crate::lvalue::LvalueError) -> InterpreterError {
    match e {
        crate::lvalue::LvalueError::IndexOutOfBounds(i) => InterpreterError::IndexOutOfBounds(i),
        other => InterpreterError::TypeMismatch(other.to_string()),
    }
}
