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
fn size_lit() {
    ok(r#"workflow f() -> Size { 42 }"#);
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
        workflow f() -> Size {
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
fn for_loop() {
    ok(r#"
        workflow f() -> [String] {
            let items = ["a", "b"]
            for item in items {
                tool "process {item}"
            }
        }
    "#);
}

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
        workflow f() -> Size {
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
    ok(r#"workflow f() -> String { user "name?" }"#);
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
fn prompt_oracle_mode() {
    // Tool prompts are oracles — they can return any declared type.
    ok(r#"
        type Plan = { steps: [String], goal: String }
        workflow f() -> Plan {
            let p: Plan = tool "make a plan"
            p
        }
    "#);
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
fn err_user_is_not_oracle() {
    // user always returns String — cannot be checked against non-String.
    err(
        r#"
            workflow f() -> Size {
                let x: Size = user "give me a number"
                x
            }
        "#,
        "type mismatch",
    );
}

#[test]
fn err_agent_is_not_oracle() {
    // agent always returns String — cannot be checked against non-String.
    err(
        r#"
            type Plan = { steps: [String] }
            workflow f() -> Plan {
                let p: Plan = agent "make a plan"
                p
            }
        "#,
        "type mismatch",
    );
}

// ===========================================================================
// Data constructors
// ===========================================================================

#[test]
fn array_lit() {
    ok(r#"
        workflow f() -> [String] {
            ["a", "b", "c"]
        }
    "#);
}

#[test]
fn empty_array_checked() {
    // Empty array in checking position: `[] ⇐ [T]` should succeed.
    ok(r#"
        workflow f() -> [String] {
            var items: [String] = []
            items
        }
    "#);
}

#[test]
fn empty_array_comparison() {
    // Comparing array to empty array should work.
    ok(r#"
        workflow f() -> Bool {
            let items = ["a", "b"]
            items == []
        }
    "#);
}

#[test]
fn record_lit() {
    ok(r#"
        workflow f() -> { name: String, age: Size } {
            { name = "Alice", age = 30 }
        }
    "#);
}

#[test]
fn record_update() {
    ok(r#"
        workflow f() -> { name: String, age: Size } {
            let r = { name = "Alice", age = 30 }
            { r | name = "Bob" }
        }
    "#);
}

#[test]
fn field_access() {
    ok(r#"
        workflow f() -> String {
            let r = { name = "Alice", age = 30 }
            r.name
        }
    "#);
}

#[test]
fn index_expr() {
    ok(r#"
        workflow f() -> String {
            let arr = ["a", "b"]
            arr[0]
        }
    "#);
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

// ===========================================================================
// Subtyping
// ===========================================================================

#[test]
fn record_width_subtype() {
    // A record with more fields is a subtype of a record with fewer.
    ok(r#"
        workflow f() -> { name: String } {
            { name = "Alice", age = 30 }
        }
    "#);
}

#[test]
fn record_depth_subtype() {
    // Covariant field types.
    ok(r#"
        workflow f() -> { person: { name: String } } {
            { person = { name = "Alice", age = 30 } }
        }
    "#);
}

#[test]
fn record_permutation() {
    // Field order is irrelevant — set-of-fields semantics.
    ok(r#"
        workflow f() -> { age: Size, name: String } {
            { name = "Alice", age = 30 }
        }
    "#);
}

#[test]
fn array_covariance() {
    // [{ name, age }] ≤ [{ name }]
    ok(r#"
        workflow f() -> [{ name: String }] {
            [{ name = "Alice", age = 30 }]
        }
    "#);
}

#[test]
fn subtype_reflexivity() {
    ok(r#"workflow f() -> String { "hello" }"#);
    ok(r#"workflow f() -> Size { 42 }"#);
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

#[test]
fn type_decl_record() {
    ok(r#"
        type Person = { name: String, age: Size }
        workflow f() -> Person {
            { name = "Alice", age = 30 }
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
            workflow f() -> Size {
                let x: Size = "hello"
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
fn err_field_access_non_record() {
    err(
        r#"
            workflow f() -> String {
                let x = "hello"
                x.name
            }
        "#,
        "record",
    );
}

#[test]
fn err_field_not_found() {
    err(
        r#"
            workflow f() -> String {
                let r = { name = "Alice" }
                r.age
            }
        "#,
        "not found",
    );
}

#[test]
fn err_index_non_array() {
    err(
        r#"
            workflow f() -> String {
                let x = "hello"
                x[0]
            }
        "#,
        "array",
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
fn err_for_non_array() {
    err(
        r#"
            workflow f() -> [String] {
                for item in "not an array" {
                    item
                }
            }
        "#,
        "array",
    );
}

#[test]
fn err_workflow_return_mismatch() {
    err(
        r#"
            workflow f() -> Size {
                "wrong type"
            }
        "#,
        "type mismatch",
    );
}

#[test]
fn err_record_width_not_subtype() {
    // Missing required field — { name } is NOT ≤ { name, age }
    err(
        r#"
            workflow f() -> { name: String, age: Size } {
                { name = "Alice" }
            }
        "#,
        "type mismatch",
    );
}

#[test]
fn err_heterogeneous_array() {
    err(
        r#"
            workflow f() -> [String] {
                ["hello", 42]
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
            workflow f() -> Size {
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
        workflow f() -> Size {
            let x: Size = js 2 + 3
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
            let arr: [Size] = js [1, 2, 3]
            "done"
        }
    "#);
}

// ===========================================================================
// Field / index assignment
// ===========================================================================

#[test]
fn field_assign_basic() {
    ok(r#"
        workflow f() -> String {
            var person = { name = "John" }
            person.name = "Jane"
            person.name
        }
    "#);
}

#[test]
fn field_assign_nested() {
    ok(r#"
        workflow f() -> String {
            var person = { name = "John", address = { city = "SF" } }
            person.address.city = "NYC"
            person.address.city
        }
    "#);
}

#[test]
fn index_assign_basic() {
    ok(r#"
        workflow f() -> () {
            var arr = [1, 2, 3]
            arr[0] = 42
        }
    "#);
}

#[test]
fn field_assign_returns_unit() {
    ok(r#"
        workflow f() -> () {
            var r = { x = 1 }
            r.x = 2
        }
    "#);
}

#[test]
fn index_assign_returns_unit() {
    ok(r#"
        workflow f() -> () {
            var arr = [1, 2]
            arr[0] = 99
        }
    "#);
}

#[test]
fn err_field_assign_immutable() {
    err(r#"
        workflow f() -> () {
            let r = { name = "John" }
            r.name = "Jane"
        }
    "#, "cannot assign to immutable");
}

#[test]
fn err_index_assign_immutable() {
    err(r#"
        workflow f() -> () {
            let arr = [1, 2, 3]
            arr[0] = 42
        }
    "#, "cannot assign to immutable");
}

#[test]
fn err_field_assign_wrong_type() {
    err(r#"
        workflow f() -> () {
            var r = { name = "John" }
            r.name = 42
        }
    "#, "type mismatch");
}

#[test]
fn err_index_assign_wrong_type() {
    err(r#"
        workflow f() -> () {
            var arr = [1, 2, 3]
            arr[0] = "hello"
        }
    "#, "type mismatch");
}

#[test]
fn err_field_assign_not_record() {
    err(r#"
        workflow f() -> () {
            var x = "hello"
            x.name = "Jane"
        }
    "#, "expected record");
}

#[test]
fn err_index_assign_not_array() {
    err(r#"
        workflow f() -> () {
            var x = "hello"
            x[0] = "a"
        }
    "#, "expected array");
}

#[test]
fn err_field_assign_field_not_found() {
    err(r#"
        workflow f() -> () {
            var r = { name = "John" }
            r.age = 42
        }
    "#, "field `age` not found");
}

#[test]
fn field_assign_with_type_decl() {
    ok(r#"
        type Person = { name: String, age: Size }
        workflow f() -> () {
            var p: Person = { name = "John", age = 30 }
            p.name = "Jane"
            p.age = 31
        }
    "#);
}

// ============================================================================
// String Interpolation Tests
// ============================================================================

#[test]
fn string_interp_valid_field_access() {
    ok(r#"
        workflow f() -> String {
            let person = { name = "John" }
            "Hello {person.name}"
        }
    "#);
}

#[test]
fn string_interp_undefined_field() {
    err(r#"
        workflow f() -> String {
            let person = { name = "John" }
            "Hello {person.nonexistent}"
        }
    "#, "field `nonexistent` not found");
}

#[test]
fn string_interp_undefined_var() {
    err(r#"
        workflow f() -> String {
            "Hello {undefined_var}"
        }
    "#, "undefined variable");
}

#[test]
fn string_interp_nested_field_access() {
    ok(r#"
        type Person = { info: { name: String } }
        workflow f() -> String {
            let p: Person = { info = { name = "John" } }
            "Hello {p.info.name}"
        }
    "#);
}

#[test]
fn string_interp_simple_value() {
    ok(r#"
        workflow f() -> String {
            "Value: {42}"
        }
    "#);
}

#[test]
fn string_interp_undefined_var_fails() {
    err(r#"
        workflow f() -> String {
            "Hello {undefined_var}"
        }
    "#, "undefined variable");
}

#[test]
fn string_interp_invalid_field_fails() {
    err(r#"
        workflow f() -> String {
            let person = { name = "John" }
            "Hello {person.nonexistent}"
        }
    "#, "field");
}
