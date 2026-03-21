//! Lvalue resolution helpers for field/index assignment.
//!
//! Decomposes assignment targets (e.g. `person.name`, `arr[0]`) into a root
//! variable name plus a sequence of path segments, and provides a setter that
//! navigates a JSON value along that path.

use std::fmt;
use serde_json::Value as JsonValue;
use syntax::Expr;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Lightweight error returned by lvalue helpers. The caller maps this to the
/// appropriate `InterpreterError` variant.
#[derive(Debug, PartialEq, Eq)]
pub enum LvalueError {
    /// The expression is not a valid assignment target.
    InvalidTarget,
    /// Expected a JSON object but found something else.
    ExpectedRecord,
    /// Expected a JSON array but found something else.
    ExpectedArray,
    /// Array index is out of bounds.
    IndexOutOfBounds(usize),
}

impl fmt::Display for LvalueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LvalueError::InvalidTarget => write!(f, "invalid assignment target"),
            LvalueError::ExpectedRecord => write!(f, "expected record"),
            LvalueError::ExpectedArray => write!(f, "expected array"),
            LvalueError::IndexOutOfBounds(i) => write!(f, "index out of bounds: {i}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Path segment types
// ---------------------------------------------------------------------------

/// A segment in a static lvalue path. Index segments defer evaluation – the
/// caller is responsible for evaluating the contained `Expr` to a `usize`.
#[derive(Debug)]
pub enum LvalueSegment<'a> {
    Field(String),
    Index(&'a Expr),
}

/// A fully resolved path operation (indices already evaluated to `usize`).
pub enum ResolvedPathOp {
    Field(String),
    Index(usize),
}

// ---------------------------------------------------------------------------
// collect_lvalue_path
// ---------------------------------------------------------------------------

/// Decompose an lvalue expression into its root variable name and a sequence
/// of path segments. Index sub-expressions are captured but not yet evaluated.
///
/// Returns `Err(LvalueError::InvalidTarget)` when the expression is not a
/// valid assignment target.
pub fn collect_lvalue_path(expr: &Expr) -> Result<(String, Vec<LvalueSegment<'_>>), LvalueError> {
    match expr {
        Expr::Var(ident) => Ok((ident.name.clone(), vec![])),
        Expr::FieldAccess { base, field } => {
            let (root, mut path) = collect_lvalue_path(base)?;
            path.push(LvalueSegment::Field(field.name.clone()));
            Ok((root, path))
        }
        Expr::Index { base, index } => {
            let (root, mut path) = collect_lvalue_path(base)?;
            path.push(LvalueSegment::Index(index));
            Ok((root, path))
        }
        _ => Err(LvalueError::InvalidTarget),
    }
}

// ---------------------------------------------------------------------------
// set_nested
// ---------------------------------------------------------------------------

/// Navigate a JSON value along the given resolved path and set the leaf to
/// `value`.
///
/// Returns an `LvalueError` when the path does not match the JSON structure
/// (e.g. accessing a field on a non-object, or an index on a non-array / out
/// of bounds).
pub fn set_nested(root: &mut JsonValue, path: &[ResolvedPathOp], value: JsonValue) -> Result<(), LvalueError> {
    if path.is_empty() {
        *root = value;
        return Ok(());
    }
    let (head, tail) = path.split_first().unwrap();
    match head {
        ResolvedPathOp::Field(name) => {
            let obj = root.as_object_mut()
                .ok_or(LvalueError::ExpectedRecord)?;
            let entry = obj.entry(name.clone()).or_insert(JsonValue::Null);
            set_nested(entry, tail, value)
        }
        ResolvedPathOp::Index(i) => {
            let arr = root.as_array_mut()
                .ok_or(LvalueError::ExpectedArray)?;
            let entry = arr.get_mut(*i)
                .ok_or(LvalueError::IndexOutOfBounds(*i))?;
            set_nested(entry, tail, value)
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn set_nested_flat_field() {
        let mut root = json!({"a": 1});
        let path = vec![ResolvedPathOp::Field("a".into())];
        set_nested(&mut root, &path, json!(42)).unwrap();
        assert_eq!(root, json!({"a": 42}));
    }

    #[test]
    fn set_nested_deep_field() {
        let mut root = json!({"a": {"b": 1}});
        let path = vec![
            ResolvedPathOp::Field("a".into()),
            ResolvedPathOp::Field("b".into()),
        ];
        set_nested(&mut root, &path, json!(99)).unwrap();
        assert_eq!(root, json!({"a": {"b": 99}}));
    }

    #[test]
    fn set_nested_array_index() {
        let mut root = json!([10, 20, 30]);
        let path = vec![ResolvedPathOp::Index(1)];
        set_nested(&mut root, &path, json!(77)).unwrap();
        assert_eq!(root, json!([10, 77, 30]));
    }

    #[test]
    fn set_nested_mixed_path() {
        let mut root = json!({"items": [{"name": "old"}]});
        let path = vec![
            ResolvedPathOp::Field("items".into()),
            ResolvedPathOp::Index(0),
            ResolvedPathOp::Field("name".into()),
        ];
        set_nested(&mut root, &path, json!("new")).unwrap();
        assert_eq!(root, json!({"items": [{"name": "new"}]}));
    }

    #[test]
    fn set_nested_empty_path_replaces_root() {
        let mut root = json!(42);
        set_nested(&mut root, &[], json!("replaced")).unwrap();
        assert_eq!(root, json!("replaced"));
    }

    #[test]
    fn set_nested_creates_missing_field() {
        let mut root = json!({});
        let path = vec![ResolvedPathOp::Field("new_key".into())];
        set_nested(&mut root, &path, json!("hello")).unwrap();
        assert_eq!(root, json!({"new_key": "hello"}));
    }

    #[test]
    fn set_nested_field_on_non_object_errors() {
        let mut root = json!(42);
        let path = vec![ResolvedPathOp::Field("a".into())];
        let err = set_nested(&mut root, &path, json!(1)).unwrap_err();
        assert_eq!(err, LvalueError::ExpectedRecord);
    }

    #[test]
    fn set_nested_index_on_non_array_errors() {
        let mut root = json!({"a": 1});
        let path = vec![ResolvedPathOp::Index(0)];
        let err = set_nested(&mut root, &path, json!(1)).unwrap_err();
        assert_eq!(err, LvalueError::ExpectedArray);
    }

    #[test]
    fn set_nested_index_out_of_bounds_errors() {
        let mut root = json!([1, 2]);
        let path = vec![ResolvedPathOp::Index(5)];
        let err = set_nested(&mut root, &path, json!(1)).unwrap_err();
        assert_eq!(err, LvalueError::IndexOutOfBounds(5));
    }

    #[test]
    fn collect_lvalue_path_var() {
        use syntax::{Ident, Span};
        let expr = Expr::Var(Ident { name: "x".into(), span: Span::dummy() });
        let (root, segs) = collect_lvalue_path(&expr).unwrap();
        assert_eq!(root, "x");
        assert!(segs.is_empty());
    }

    #[test]
    fn collect_lvalue_path_field_access() {
        use syntax::{Ident, Span};
        let base = Expr::Var(Ident { name: "obj".into(), span: Span::dummy() });
        let expr = Expr::FieldAccess {
            base: Box::new(base),
            field: Ident { name: "key".into(), span: Span::dummy() },
        };
        let (root, segs) = collect_lvalue_path(&expr).unwrap();
        assert_eq!(root, "obj");
        assert_eq!(segs.len(), 1);
        assert!(matches!(&segs[0], LvalueSegment::Field(f) if f == "key"));
    }

    #[test]
    fn collect_lvalue_path_nested_field_access() {
        use syntax::{Ident, Span};
        let base = Expr::Var(Ident { name: "obj".into(), span: Span::dummy() });
        let mid = Expr::FieldAccess {
            base: Box::new(base),
            field: Ident { name: "inner".into(), span: Span::dummy() },
        };
        let expr = Expr::FieldAccess {
            base: Box::new(mid),
            field: Ident { name: "leaf".into(), span: Span::dummy() },
        };
        let (root, segs) = collect_lvalue_path(&expr).unwrap();
        assert_eq!(root, "obj");
        assert_eq!(segs.len(), 2);
        assert!(matches!(&segs[0], LvalueSegment::Field(f) if f == "inner"));
        assert!(matches!(&segs[1], LvalueSegment::Field(f) if f == "leaf"));
    }

    #[test]
    fn collect_lvalue_path_index_access() {
        use syntax::{Ident, Span};
        let base = Expr::Var(Ident { name: "arr".into(), span: Span::dummy() });
        let index_expr = Expr::SizeLit { value: 0, span: Span::dummy() };
        let expr = Expr::Index {
            base: Box::new(base),
            index: Box::new(index_expr),
        };
        let (root, segs) = collect_lvalue_path(&expr).unwrap();
        assert_eq!(root, "arr");
        assert_eq!(segs.len(), 1);
        assert!(matches!(&segs[0], LvalueSegment::Index(_)));
    }

    #[test]
    fn collect_lvalue_path_invalid_target() {
        use syntax::{LitStr, Span};
        let expr = Expr::StringLit(LitStr { value: "not valid".into(), span: Span::dummy(), parts: vec![] });
        let err = collect_lvalue_path(&expr).unwrap_err();
        assert_eq!(err, LvalueError::InvalidTarget);
    }
}
