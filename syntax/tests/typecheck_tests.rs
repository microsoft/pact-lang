//! TDD tests for the bidirectional type checker.
//!
//! Each test parses a HADL program, runs `check_program`, and asserts the result.
//! Tests are organized by category: literals, bindings, control flow, data, etc.

use syntax::check::*;
use syntax::*;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Parse a HADL program and type-check it. Returns Ok(()) or the errors.
fn check(src: &str) -> Result<(), Vec<TypeError>> {
    let program: Program = syntax::parse_program(src).expect("parse failed");
    check_program(&program)
}

/// Assert that a program type-checks successfully.
fn ok(src: &str) {
    match check(src) {
        Ok(()) => {}
        Err(errs) => {
            for e in &errs {
                eprintln!("  error: {e}");
            }
            panic!("expected OK, got {} error(s)", errs.len());
        }
    }
}

/// Assert that a program fails type-checking with at least one error
/// whose Display message contains the given substring.
fn err(src: &str, expected_substring: &str) {
    match check(src) {
        Ok(()) => panic!("expected type error containing '{expected_substring}', but got Ok"),
        Err(errs) => {
            let any_match = errs.iter().any(|e| format!("{e}").contains(expected_substring));
            if !any_match {
                eprintln!("expected error containing: '{expected_substring}'");
                for e in &errs {
                    eprintln!("  got: {e}");
                }
                panic!("no error matched");
            }
        }
    }
}

// ===========================================================================
// Literal expressions
// ===========================================================================

#[test]
fn string_lit() {
    ok(r#"workflow f() -> String { "hello" }"#);
}

#[test]
fn number_lit() {
    ok(r#"workflow f() -> Number { 42 }"#);
}

#[test]
fn bool_lit() {
    ok(r#"workflow f() -> Bool { true }"#);
}

// ===========================================================================
// Variable bindings
// ===========================================================================

#[test]
fn var_lookup() {
    ok(r#"
        workflow f() -> String {
            let x = "hi"
            x
        }
    "#);
}

#[test]
fn let_annotated() {
    ok(r#"
        workflow f() -> String {
            let x: String = "hi"
            x
        }
    "#);
}

#[test]
fn let_infer() {
    ok(r#"
        workflow f() -> Number {
            let x = 42
            x
        }
    "#);
}

#[test]
fn var_mutable_and_assign() {
    ok(r#"
        workflow f() -> String {
            var x = "hi"
            x = "bye"
            x
        }
    "#);
}

#[test]
fn assign_returns_unit() {
    // Assignment produces Unit, so the workflow returns the last expr (x).
    ok(r#"
        workflow f() -> String {
            var x = "hi"
            x = "bye"
            x
        }
    "#);
}

// ===========================================================================
// Control flow
// ===========================================================================

#[test]
fn while_loop_returns_unit() {
    ok(r#"
        workflow f() -> () {
            var done = false
            while (done == false) {
                done = true
            }
        }
    "#);
}

#[test]
fn if_else_same_type() {
    ok(r#"
        workflow f() -> String {
            if (true) { "yes" } else { "no" }
        }
    "#);
}

#[test]
fn if_no_else_returns_unit() {
    ok(r#"
        workflow f() -> () {
            if (true) { "side effect" }
        }
    "#);
}

#[test]
fn seq_returns_last() {
    ok(r#"
        workflow f() -> Number {
            "ignored"
            42
        }
    "#);
}

// ===========================================================================
// Prompts
// ===========================================================================

#[test]
fn user_prompt_infers_string() {
    ok(r#"workflow f() -> String { ask "name?" }"#);
}

#[test]
fn tool_oracle_in_return_position() {
    // Tool as oracle: checked against workflow return type String.
    ok(r#"workflow f() -> String { tool "do it" }"#);
}

#[test]
fn tool_requires_annotation() {
    // Unannotated tool binding is a type error.
    err(r#"
        workflow f() -> String {
            let x = tool "do it"
            x
        }
    "#, "tool calls require a type annotation");
}

#[test]
fn agent_prompt_infers_string() {
    ok(r#"workflow f() -> String { agent "think" }"#);
}

#[test]
fn tool_in_condition() {
    // Tool as oracle: `if (tool "...") { }` checks tool against Bool.
    ok(r#"
        workflow f() -> String {
            if (tool "is it sunny?") {
                "yes"
            } else {
                "no"
            }
        }
    "#);
}

#[test]
fn tool_in_while_condition() {
    ok(r#"
        workflow f() -> () {
            while (tool "should I continue?") {
                tool "do work"
            }
        }
    "#);
}

#[test]
fn tool_assign_to_typed_var() {
    // Tool oracle via assignment to a mutable variable with known type.
    ok(r#"
        workflow f() -> () {
            var done: Bool = tool "are we done?"
            while (done == false) {
                done = tool "are we done now?"
            }
        }
    "#);
}

#[test]
fn err_ask_is_not_oracle() {
    // ask always returns String — cannot be checked against non-String.
    err(
        r#"
            workflow f() -> Number {
                let x: Number = ask "give me a number"
                x
            }
        "#,
        "type mismatch",
    );
}

// ===========================================================================
// Operators (comparisons)
// ===========================================================================

#[test]
fn eq_returns_bool() {
    ok(r#"
        workflow f() -> Bool {
            "a" == "b"
        }
    "#);
}

#[test]
fn neq_returns_bool() {
    ok(r#"
        workflow f() -> Bool {
            "a" != "b"
        }
    "#);
}

#[test]
fn lt_returns_bool() {
    ok(r#"workflow f() -> Bool { 1 < 2 }"#);
}

#[test]
fn le_returns_bool() {
    ok(r#"workflow f() -> Bool { 1 <= 2 }"#);
}

#[test]
fn gt_returns_bool() {
    ok(r#"workflow f() -> Bool { 2 > 1 }"#);
}

#[test]
fn ge_returns_bool() {
    ok(r#"workflow f() -> Bool { 2 >= 1 }"#);
}

#[test]
fn subtype_reflexivity() {
    ok(r#"workflow f() -> String { "hello" }"#);
    ok(r#"workflow f() -> Number { 42 }"#);
    ok(r#"workflow f() -> Bool { true }"#);
    ok(r#"workflow f() -> () { while (true) { "loop" } }"#);
}

// ===========================================================================
// Workflow typing
// ===========================================================================

#[test]
fn workflow_body_matches_return() {
    ok(r#"workflow f() -> String { "hello" }"#);
}

#[test]
fn workflow_params_in_scope() {
    ok(r#"
        workflow greet(name: String) -> String {
            tool "hello {name}"
        }
    "#);
}

#[test]
fn workflow_calls_workflow() {
    // A workflow with params should have an arrow type available in scope
    // of later workflows (or at least be registered).
    ok(r#"
        workflow helper(x: String) -> String {
            tool "process {x}"
        }
        workflow main() -> String {
            let h = helper
            "done"
        }
    "#);
}

// ===========================================================================
// Type declarations
// ===========================================================================

#[test]
fn type_decl_resolves() {
    ok(r#"
        type Name = String
        workflow f() -> Name {
            "Alice"
        }
    "#);
}

// ===========================================================================
// Error cases
// ===========================================================================

#[test]
fn err_undefined_variable() {
    err(
        r#"workflow f() -> String { x }"#,
        "undefined variable",
    );
}

#[test]
fn err_type_mismatch_let() {
    err(
        r#"
            workflow f() -> Number {
                let x: Number = "hello"
                x
            }
        "#,
        "type mismatch",
    );
}

#[test]
fn err_assign_immutable() {
    err(
        r#"
            workflow f() -> String {
                let x = "hi"
                x = "bye"
                x
            }
        "#,
        "immutable",
    );
}

#[test]
fn err_assign_type_mismatch() {
    err(
        r#"
            workflow f() -> String {
                var x = "hi"
                x = 42
                x
            }
        "#,
        "type mismatch",
    );
}

#[test]
fn err_if_branch_mismatch() {
    err(
        r#"
            workflow f() -> String {
                if (true) { 42 } else { "hello" }
            }
        "#,
        "type mismatch",
    );
}

#[test]
fn err_non_bool_condition() {
    err(
        r#"
            workflow f() -> () {
                if ("not a bool") { "body" }
            }
        "#,
        "Bool",
    );
}

#[test]
fn err_undefined_type() {
    err(
        r#"
            workflow f() -> Foo {
                "hello"
            }
        "#,
        "undefined type",
    );
}

#[test]
fn err_workflow_return_mismatch() {
    err(
        r#"
            workflow f() -> Number {
                "wrong type"
            }
        "#,
        "type mismatch",
    );
}

// ===========================================================================
// JavaScript interop (js expressions)
// ===========================================================================

#[test]
fn js_requires_annotation() {
    // Unannotated `js` binding is a type error — same as tool.
    err(
        r#"
            workflow f() -> Number {
                let x = js 2 + 3
                x
            }
        "#,
        "tool calls require a type annotation",
    );
}

#[test]
fn js_with_annotation_succeeds() {
    // Annotated `js` binding should pass — the annotation provides a checking type.
    ok(r#"
        workflow f() -> Number {
            let x: Number = js 2 + 3
            x
        }
    "#);
}

#[test]
fn js_in_return_position() {
    // `js` can serve as the workflow return value when checked against return type.
    ok(r#"
        workflow f() -> String {
            js "hello"
        }
    "#);
}

#[test]
fn js_in_condition() {
    // `js` checked against Bool via annotation, then used in condition.
    // (js greedily consumes to newline, so it cannot appear inline in `if(...)`)
    ok(r#"
        workflow f() -> String {
            let cond: Bool = js true
            if (cond) {
                "yes"
            } else {
                "no"
            }
        }
    "#);
}

#[test]
fn js_any_type_when_checked() {
    // js can produce any type when a type annotation is provided.
    ok(r#"
        workflow f() -> String {
            let arr: Schema = js [1, 2, 3]
            "done"
        }
    "#);
}

// ---------------------------------------------------------------------------
// Enforce
// ---------------------------------------------------------------------------

#[test]
fn enforce_policy_variable() {
    ok(r#"
        workflow f() -> String {
            let rules: Policy = tool "generate"
            enforce rules
            "done"
        }
    "#);
}

#[test]
fn enforce_named_policy_type() {
    ok(r#"
        type Rules = Policy
        workflow f() -> String {
            let r: Rules = tool "generate"
            enforce r
            "done"
        }
    "#);
}

#[test]
fn err_enforce_string_variable() {
    err(r#"
        workflow f() -> String {
            let x = "hello"
            enforce x
            "done"
        }
    "#, "type mismatch");
}

#[test]
fn err_enforce_undefined_variable() {
    err(r#"
        workflow f() -> String {
            enforce nonexistent
            "done"
        }
    "#, "undefined variable");
}
