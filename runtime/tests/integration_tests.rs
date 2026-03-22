//! End-to-end integration tests for HADL.
//!
//! Each test exercises the full pipeline:
//!   parse .hadl source → typecheck → interpret → verify JSON output
//!
//! These replace the old codegen_tests.rs and roundtrip_tests.rs that were
//! deleted during the pest migration.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value as JsonValue;

use runtime::{InputProvider, Interpreter, InterpreterContext};
use types::RuntimeError;

// ---------------------------------------------------------------------------
// Test infrastructure
// ---------------------------------------------------------------------------

/// Mock input provider that yields successive values from a list.
/// Each call to `prompt` returns the next item; wraps around to "" if exhausted.
struct MockInput {
    responses: Vec<String>,
    cursor: AtomicUsize,
}

impl MockInput {
    fn new(responses: Vec<String>) -> Self {
        Self {
            responses,
            cursor: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl InputProvider for MockInput {
    async fn prompt(&self, _msg: &str) -> Result<String, RuntimeError> {
        let idx = self.cursor.fetch_add(1, Ordering::SeqCst);
        Ok(self.responses.get(idx).cloned().unwrap_or_default())
    }
}

fn make_ctx(inputs: Vec<String>) -> InterpreterContext<MockInput> {
    InterpreterContext {
        input_provider: Arc::new(MockInput::new(inputs)),
        copilot_client: None,
        policy_validator: None,
        event_tx: None,
    }
}

/// Run the full pipeline: parse → typecheck → interpret.
/// Returns either the resulting JSON value or an error string.
async fn run(src: &str, inputs: Vec<String>) -> Result<JsonValue, String> {
    let program = syntax::parse_program(src).map_err(|e| e.to_string())?;

    if let Err(errors) = syntax::check_program(&program) {
        return Err(errors
            .iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join(", "));
    }

    let mut interp = Interpreter::new(make_ctx(inputs));
    interp.run(&program, &HashMap::new()).await.map_err(|e| e.to_string())
}

/// Run the full pipeline and assert success, returning the JSON value.
async fn run_ok(src: &str, inputs: Vec<String>) -> JsonValue {
    run(src, inputs).await.expect("pipeline should succeed")
}

/// Run the pipeline and assert it fails (parse or typecheck or interpret).
async fn run_err(src: &str, inputs: Vec<String>) -> String {
    run(src, inputs)
        .await
        .expect_err("pipeline should fail")
}

// ===========================================================================
// 1. Literals
// ===========================================================================

#[tokio::test]
async fn e2e_string_lit() {
    let val = run_ok(r#"workflow f() -> String { "hello" }"#, vec![]).await;
    assert_eq!(val, JsonValue::String("hello".into()));
}

#[tokio::test]
async fn e2e_size_lit() {
    let val = run_ok(r#"workflow f() -> Size { 42 }"#, vec![]).await;
    assert_eq!(val, JsonValue::Number(42.into()));
}

#[tokio::test]
async fn e2e_bool_lit() {
    let val = run_ok(r#"workflow f() -> Bool { true }"#, vec![]).await;
    assert_eq!(val, JsonValue::Bool(true));
}

#[tokio::test]
async fn e2e_bool_false_lit() {
    let val = run_ok(r#"workflow f() -> Bool { false }"#, vec![]).await;
    assert_eq!(val, JsonValue::Bool(false));
}

// ===========================================================================
// 2. Bindings
// ===========================================================================

#[tokio::test]
async fn e2e_let_binding() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            let x = "hi"
            x
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::String("hi".into()));
}

#[tokio::test]
async fn e2e_var_and_assign() {
    let val = run_ok(
        r#"
        workflow f() -> Size {
            var x: Size = 1
            x = 2
            x
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Number(2.into()));
}

#[tokio::test]
async fn e2e_let_with_type_annotation() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            let greeting: String = "howdy"
            greeting
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::String("howdy".into()));
}

// ===========================================================================
// 3. Control flow
// ===========================================================================

#[tokio::test]
async fn e2e_if_else_true_branch() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            if (true) { "yes" } else { "no" }
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::String("yes".into()));
}

#[tokio::test]
async fn e2e_if_else_false_branch() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            if (false) { "yes" } else { "no" }
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::String("no".into()));
}

#[tokio::test]
async fn e2e_if_no_else() {
    // if-without-else used for side effects; returns null when condition is false.
    let val = run_ok(
        r#"
        workflow f() -> Size {
            var x: Size = 10
            if (false) { x = 99 }
            x
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Number(10.into()));
}

#[tokio::test]
async fn e2e_if_no_else_true() {
    // When the if-branch fires, the side-effect should take place.
    let val = run_ok(
        r#"
        workflow f() -> Size {
            var x: Size = 10
            if (true) { x = 42 }
            x
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Number(42.into()));
}

#[tokio::test]
async fn e2e_for_loop() {
    let val = run_ok(
        r#"
        workflow f() -> [Size] {
            let items = [1, 2, 3]
            for x in items { x }
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(
        val,
        JsonValue::Array(vec![
            JsonValue::Number(1.into()),
            JsonValue::Number(2.into()),
            JsonValue::Number(3.into()),
        ])
    );
}

#[tokio::test]
async fn e2e_for_loop_over_inline_array() {
    let val = run_ok(
        r#"
        workflow f() -> [Bool] {
            for b in [true, false, true] { b }
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(
        val,
        JsonValue::Array(vec![
            JsonValue::Bool(true),
            JsonValue::Bool(false),
            JsonValue::Bool(true),
        ])
    );
}

#[tokio::test]
async fn e2e_while_loop() {
    // HADL's native `<` for the condition; JS for arithmetic increment.
    // While returns null but we read `i` afterwards.
    let val = run_ok(
        r#"
        workflow f() -> Size {
            var i: Size = 0
            while (i < 3) {
                i = js i + 1
            }
            i
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val.as_f64().unwrap(), 3.0);
}

// ===========================================================================
// 4. Data constructors
// ===========================================================================

#[tokio::test]
async fn e2e_array() {
    let val = run_ok(
        r#"
        workflow f() -> [Size] {
            [10, 20, 30]
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(
        val,
        JsonValue::Array(vec![
            JsonValue::Number(10.into()),
            JsonValue::Number(20.into()),
            JsonValue::Number(30.into()),
        ])
    );
}

#[tokio::test]
async fn e2e_record() {
    let val = run_ok(
        r#"
        workflow f() -> { name: String, age: Size } {
            { name = "John", age = 42 }
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val["name"], JsonValue::String("John".into()));
    assert_eq!(val["age"], JsonValue::Number(42.into()));
}

#[tokio::test]
async fn e2e_record_update() {
    let val = run_ok(
        r#"
        workflow f() -> { name: String, age: Size } {
            let r = { name = "John", age = 42 }
            { r | name = "Jane" }
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val["name"], JsonValue::String("Jane".into()));
    assert_eq!(val["age"], JsonValue::Number(42.into()));
}

#[tokio::test]
async fn e2e_field_access() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            let r = { name = "Alice", age = 30 }
            r.name
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::String("Alice".into()));
}

#[tokio::test]
async fn e2e_index_access() {
    let val = run_ok(
        r#"
        workflow f() -> Size {
            let arr = [100, 200, 300]
            arr[1]
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Number(200.into()));
}

#[tokio::test]
async fn e2e_nested_field_access() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            let outer = { inner = { value = "deep" } }
            outer.inner.value
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::String("deep".into()));
}

// ===========================================================================
// 5. User input
// ===========================================================================

#[tokio::test]
async fn e2e_user_prompt() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            user "What is your name?"
        }
        "#,
        vec!["Alice".into()],
    )
    .await;
    assert_eq!(val, JsonValue::String("Alice".into()));
}

#[tokio::test]
async fn e2e_user_prompt_multiple() {
    // Two successive user prompts should consume successive mock inputs.
    let val = run_ok(
        r#"
        workflow f() -> String {
            let first = user "First?"
            let second = user "Second?"
            second
        }
        "#,
        vec!["alpha".into(), "beta".into()],
    )
    .await;
    assert_eq!(val, JsonValue::String("beta".into()));
}

// ===========================================================================
// 6. JS interop
// ===========================================================================

#[tokio::test]
async fn e2e_js_expression() {
    let val = run_ok(
        r#"
        workflow f() -> Size {
            let x: Size = js 2 + 3
            x
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val.as_f64().unwrap(), 5.0);
}

#[tokio::test]
async fn e2e_js_with_hadl_vars() {
    let val = run_ok(
        r#"
        workflow f() -> Size {
            let x: Size = 10
            let y: Size = js x + 5
            y
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val.as_f64().unwrap(), 15.0);
}

#[tokio::test]
async fn e2e_js_persistence() {
    // JS context persists across expressions: a var defined in one is visible in the next.
    let val = run_ok(
        r#"
        workflow f() -> Size {
            let a: Size = js { var counter = 0; counter }
            let b: Size = js { counter += 1; counter }
            b
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val.as_f64().unwrap(), 1.0);
}

#[tokio::test]
async fn e2e_js_string_concat() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            let name = "world"
            let greeting: String = js "Hello, " + name + "!"
            greeting
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::String("Hello, world!".into()));
}

#[tokio::test]
async fn e2e_js_writeback_mutable() {
    // When JS modifies a mutable HADL variable, the change propagates back.
    let val = run_ok(
        r#"
        workflow f() -> Size {
            var x: Size = 5
            let _: Size = js x = 42
            x
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::from(42));
}

#[tokio::test]
async fn e2e_js_writeback_immutable_unchanged() {
    // JS reassigning an immutable HADL variable does NOT propagate back.
    let val = run_ok(
        r#"
        workflow f() -> Size {
            let x: Size = 5
            let _: Size = js x = 99
            x
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::from(5));
}

// ===========================================================================
// 7. Type errors (caught at typecheck stage)
// ===========================================================================

#[tokio::test]
async fn e2e_type_error_detected() {
    // Workflow declares -> String but body evaluates to Size.
    let err = run_err(r#"workflow f() -> String { 42 }"#, vec![]).await;
    // The typecheck error should mention a type mismatch.
    assert!(
        err.contains("mismatch") || err.contains("subtype"),
        "expected type mismatch error, got: {err}"
    );
}

#[tokio::test]
async fn e2e_tool_requires_annotation() {
    // `let x = tool "..."` without a type annotation should fail.
    let err = run_err(
        r#"
        workflow f() -> String {
            let x = tool "do something"
            x
        }
        "#,
        vec![],
    )
    .await;
    assert!(
        err.contains("annotation") || err.contains("tool"),
        "expected annotation-required error, got: {err}"
    );
}

#[tokio::test]
async fn e2e_undefined_variable_type_error() {
    let err = run_err(
        r#"
        workflow f() -> String {
            x
        }
        "#,
        vec![],
    )
    .await;
    assert!(
        err.contains("undefined") || err.contains("variable"),
        "expected undefined variable error, got: {err}"
    );
}

// ===========================================================================
// 8. Comparisons
// ===========================================================================

#[tokio::test]
async fn e2e_equality() {
    let val = run_ok(
        r#"
        workflow f() -> Bool {
            "a" == "a"
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Bool(true));
}

#[tokio::test]
async fn e2e_equality_false() {
    let val = run_ok(
        r#"
        workflow f() -> Bool {
            "a" == "b"
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Bool(false));
}

#[tokio::test]
async fn e2e_inequality() {
    let val = run_ok(
        r#"
        workflow f() -> Bool {
            1 != 2
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Bool(true));
}

#[tokio::test]
async fn e2e_inequality_false() {
    let val = run_ok(
        r#"
        workflow f() -> Bool {
            1 != 1
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Bool(false));
}

#[tokio::test]
async fn e2e_less_than() {
    let val = run_ok(
        r#"
        workflow f() -> Bool {
            1 < 2
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Bool(true));
}

#[tokio::test]
async fn e2e_greater_equal() {
    let val = run_ok(
        r#"
        workflow f() -> Bool {
            5 >= 5
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Bool(true));
}

// ===========================================================================
// 9. Sequencing & expressions as statements
// ===========================================================================

#[tokio::test]
async fn e2e_seq_returns_last() {
    // Seq evaluates all expressions but returns only the last value.
    let val = run_ok(
        r#"
        workflow f() -> Size {
            "ignored"
            true
            42
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val, JsonValue::Number(42.into()));
}

// ===========================================================================
// 10. Custom type declarations
// ===========================================================================

#[tokio::test]
async fn e2e_type_decl_record() {
    let val = run_ok(
        r#"
        type Person = { name: String, age: Size }

        workflow f() -> Person {
            { name = "Eve", age = 25 }
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(val["name"], JsonValue::String("Eve".into()));
    assert_eq!(val["age"], JsonValue::Number(25.into()));
}

// ===========================================================================
// 11. Tool / agent fallback (no copilot client)
// ===========================================================================

#[tokio::test]
async fn e2e_tool_fallback() {
    // Without a copilot client, tool returns a deterministic placeholder.
    let val = run_ok(
        r#"
        workflow f() -> String {
            let result: String = tool "translate hello"
            result
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(
        val,
        JsonValue::String("[tool result for: translate hello]".into())
    );
}

#[tokio::test]
async fn e2e_agent_fallback() {
    let val = run_ok(
        r#"
        workflow f() -> String {
            let result: String = agent "plan a trip"
            result
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(
        val,
        JsonValue::String("[agent result for: plan a trip]".into())
    );
}

// ===========================================================================
// 12. String interpolation in prompts
// ===========================================================================

#[tokio::test]
async fn e2e_tool_interpolation() {
    // Variable values are interpolated into tool prompt strings.
    let val = run_ok(
        r#"
        workflow f() -> String {
            let lang = "rust"
            let result: String = tool "search for {lang}"
            result
        }
        "#,
        vec![],
    )
    .await;
    assert_eq!(
        val,
        JsonValue::String("[tool result for: search for rust]".into())
    );
}

// ===========================================================================
// 13. Composite / multi-step workflows
// ===========================================================================

#[tokio::test]
async fn e2e_multi_step_workflow() {
    // Combines let bindings, user input, tool calls, and control flow.
    let val = run_ok(
        r#"
        workflow f() -> String {
            let name = user "Name?"
            let greeting: String = tool "Greet {name}"
            greeting
        }
        "#,
        vec!["Alice".into()],
    )
    .await;
    assert_eq!(
        val,
        JsonValue::String("[tool result for: Greet Alice]".into())
    );
}

#[tokio::test]
async fn e2e_loop_with_user_input() {
    // A for loop that processes multiple user inputs.
    let val = run_ok(
        r#"
        workflow f() -> [String] {
            let prompts = ["first", "second"]
            for p in prompts {
                user "Enter value:"
            }
        }
        "#,
        vec!["alpha".into(), "beta".into()],
    )
    .await;
    assert_eq!(
        val,
        JsonValue::Array(vec![
            JsonValue::String("alpha".into()),
            JsonValue::String("beta".into()),
        ])
    );
}

// ===========================================================================
// 14. Parse errors (pre-typecheck)
// ===========================================================================

#[tokio::test]
async fn e2e_parse_error() {
    let err = run("this is not valid hadl", vec![]).await;
    assert!(err.is_err(), "invalid source should produce a parse error");
}

// ===========================================================================
// 15. Runtime errors (post-typecheck)
// ===========================================================================

#[tokio::test]
async fn e2e_index_out_of_bounds() {
    // This passes typecheck but fails at runtime.
    let err = run_err(
        r#"
        workflow f() -> Size {
            let arr = [1, 2, 3]
            arr[99]
        }
        "#,
        vec![],
    )
    .await;
    assert!(
        err.contains("out of bounds") || err.contains("index"),
        "expected index out of bounds, got: {err}"
    );
}

#[tokio::test]
async fn e2e_assign_to_immutable_runtime_error() {
    // Assigning to a `let` binding should fail at runtime (if typecheck doesn't catch it).
    let result = run(
        r#"
        workflow f() -> String {
            let x = "a"
            x = "b"
            x
        }
        "#,
        vec![],
    )
    .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn e2e_js_nan_error() {
    let err = run_err(
        r#"workflow f() -> Size { let x: Size = js 0/0 ; x }"#,
        vec![],
    )
    .await;
    assert!(
        err.contains("NaN"),
        "expected NaN error, got: {err}"
    );
}

// ─── Workflow parameters ───────────────────────────────────────────────

/// Run with explicit workflow arguments.
async fn run_with_args(
    src: &str,
    args: HashMap<String, JsonValue>,
) -> Result<JsonValue, String> {
    let program = syntax::parse_program(src).map_err(|e| e.to_string())?;
    if let Err(errors) = syntax::check_program(&program) {
        return Err(errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(", "));
    }
    let mut interp = Interpreter::new(make_ctx(vec![]));
    interp.run(&program, &args).await.map_err(|e| e.to_string())
}

#[tokio::test]
async fn e2e_workflow_with_string_param() {
    let mut args = HashMap::new();
    args.insert("name".into(), JsonValue::String("Alice".into()));
    let result = run_with_args(
        r#"workflow greet(name: String) -> String { name }"#,
        args,
    ).await.unwrap();
    assert_eq!(result, JsonValue::String("Alice".into()));
}

#[tokio::test]
async fn e2e_workflow_with_size_param() {
    let mut args = HashMap::new();
    args.insert("x".into(), JsonValue::Number(42.into()));
    let result = run_with_args(
        r#"workflow f(x: Size) -> Size { x }"#,
        args,
    ).await.unwrap();
    assert_eq!(result, JsonValue::Number(42.into()));
}

#[tokio::test]
async fn e2e_workflow_with_multiple_params() {
    let mut args = HashMap::new();
    args.insert("a".into(), JsonValue::String("hello".into()));
    args.insert("b".into(), JsonValue::Number(10.into()));
    let result = run_with_args(
        r#"
workflow f(a: String, b: Size) -> String {
    a
}
"#,
        args,
    ).await.unwrap();
    assert_eq!(result, JsonValue::String("hello".into()));
}

#[tokio::test]
async fn e2e_workflow_missing_arg_error() {
    let result = run_with_args(
        r#"workflow f(x: String) -> String { x }"#,
        HashMap::new(),
    ).await;
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("missing workflow argument"));
}

#[tokio::test]
async fn e2e_workflow_unknown_arg_error() {
    let mut args = HashMap::new();
    args.insert("unknown".into(), JsonValue::String("oops".into()));
    let result = run_with_args(
        r#"workflow f() -> String { "ok" }"#,
        args,
    ).await;
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("unknown workflow argument"));
}

#[tokio::test]
async fn e2e_workflow_param_used_in_interpolation() {
    let mut args = HashMap::new();
    args.insert("file_path".into(), JsonValue::String("/src/main.rs".into()));
    let result = run_with_args(
        r#"
type Analysis = { filename: String, line_count: Size, summary: String }
workflow analyze(file_path: String) -> Analysis {
    tool "Analyze file at {file_path}"
}
"#,
        args,
    ).await.unwrap();
    // Tool returns placeholder string containing the interpolated path
    let s = result.as_str().unwrap();
    assert!(s.contains("/src/main.rs"));
}

// ─── Gradual schema typing ────────────────────────────────────────────

#[tokio::test]
async fn e2e_schema_to_type_conversion() {
    // Test that schema_to_type correctly converts SchemaType to Type
    use types::SchemaType;
    let schema = SchemaType::Object {
        properties: {
            let mut m = std::collections::HashMap::new();
            m.insert("name".into(), SchemaType::String { min_length: None, max_length: None, pattern: None });
            m.insert("age".into(), SchemaType::Integer { minimum: None, maximum: None });
            m
        },
        required: vec!["name".into()],
    };
    let ty = syntax::schema_to_type(&schema);
    // Should be a Record with name: String and age: Size
    match ty {
        syntax::Type::Record(fields) => {
            assert_eq!(fields.len(), 2);
            assert!(fields.iter().any(|f| f.name.name == "name"));
            assert!(fields.iter().any(|f| f.name.name == "age"));
        }
        _ => panic!("Expected Record type, got {:?}", ty),
    }
}

#[tokio::test]
async fn e2e_schema_field_access_valid() {
    // Produce a JSON Schema via js, bind it, then access fields on a conforming value
    // This tests the gradual typing path: Schema let → re-typecheck → field access
    let result = run(r#"
workflow f() -> String {
    let schema: Schema = js { ({"type":"object","properties":{"name":{"type":"string"},"age":{"type":"integer"}}}) }
    let person = { name = "John", age = 42 }
    person.name
}
"#, vec![]).await;
    // The static type checker sees person as Record, field access should work
    assert!(result.is_ok(), "expected success, got: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::String("John".into()));
}

#[tokio::test]
async fn e2e_schema_var_as_type_annotation() {
    let result = run(
"workflow f() -> String {
    let my_schema: Schema = js { ({\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"},\"age\":{\"type\":\"integer\"}}}) }
    let person: my_schema = { name = \"John\", age = 42 }
    person.name
}
", vec![]).await;
    assert!(result.is_ok(), "expected success, got: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::String("John".into()));
}

#[tokio::test]
async fn e2e_schema_field_access_deferred() {
    let result = run(
"workflow f() -> Schema {
    let schema: Schema = js { ({\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"integer\"}}}) }
    let val: schema = { x = 42 }
    val.x
}
", vec![]).await;
    assert!(result.is_ok(), "expected success, got: {:?}", result);
}

// ─── Schema mutation edge cases ───────────────────────────────────────

#[tokio::test]
async fn e2e_schema_from_js_source() {
    // Scenario 3: Schema from JS (not tool) — annotation-driven, source-agnostic
    let result = run(
"workflow f() -> Size {
    let s: Schema = js { ({\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"integer\"}}}) }
    let val: s = { x = 42 }
    val.x
}
", vec![]).await;
    assert!(result.is_ok(), "JS-sourced schema should work: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::Number(42.into()));
}

#[tokio::test]
async fn e2e_schema_in_for_loop_iteration() {
    // Scenario 5: Schema in for loop — re-evaluated each iteration
    let result = run(
"workflow f() -> Size {
    let items = [1, 2]
    for item in items {
        let s: Schema = js { ({\"type\":\"object\",\"properties\":{\"v\":{\"type\":\"integer\"}}}) }
        let data: s = { v = item }
        user \"got {data.v}\"
    }
    0
}
", vec!["".to_string(), "".to_string()]).await;
    assert!(result.is_ok(), "Schema in for loop should work: {:?}", result);
}

#[tokio::test]
async fn e2e_schema_assign_reregisters() {
    // Scenario 1: Mutable schema reassignment updates schema_type
    let result = run(
"workflow f() -> Size {
    var s: Schema = js { ({\"type\":\"object\",\"properties\":{\"a\":{\"type\":\"integer\"}}}) }
    let v1: s = { a = 1 }
    s = js { ({\"type\":\"object\",\"properties\":{\"b\":{\"type\":\"integer\"}}}) }
    let v2: s = { b = 2 }
    v2.b
}
", vec![]).await;
    assert!(result.is_ok(), "Schema reassignment should re-register: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::Number(2.into()));
}

#[tokio::test]
async fn e2e_schema_dirty_after_control_flow() {
    // Scenario 2: Schema mutated inside if body triggers recheck
    let result = run(
"workflow f() -> Size {
    var s: Schema = js { ({\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"integer\"}}}) }
    let flag = true
    if (flag == true) {
        s = js { ({\"type\":\"object\",\"properties\":{\"y\":{\"type\":\"integer\"}}}) }
    }
    let val: s = { y = 99 }
    val.y
}
", vec![]).await;
    assert!(result.is_ok(), "Schema mutation in if should trigger recheck: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::Number(99.into()));
}

#[tokio::test]
async fn e2e_nested_schema_annotation() {
    // Scenario 4: Nested schema — let x: schema_var where schema_var is itself Schema-typed
    let result = run(
"workflow f() -> Size {
    let meta: Schema = js { ({\"type\":\"object\",\"properties\":{\"val\":{\"type\":\"integer\"}}}) }
    let inner: meta = js { ({\"type\":\"object\",\"properties\":{\"n\":{\"type\":\"integer\"}}}) }
    let data: inner = { n = 7 }
    data.n
}
", vec![]).await;
    assert!(result.is_ok(), "Nested schema annotation should work: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::Number(7.into()));
}

// ─── Schema corner cases ──────────────────────────────────────────────

#[tokio::test]
async fn schema_corner_forward_reference_fails() {
    // Case 1: Schema used before definition — should fail
    let result = run(
"workflow f() -> Size {
    let data: my_schema = { x = 1 }
    let my_schema: Schema = js { ({\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"integer\"}}}) }
    data.x
}
", vec![]).await;
    assert!(result.is_err(), "Forward schema reference should fail");
}

#[tokio::test]
async fn schema_corner_array_schema() {
    // Case 2: Array schema — Schema should support index access
    let result = run(
"workflow f() -> Schema {
    let s: Schema = js { ({\"type\":\"array\",\"items\":{\"type\":\"integer\"}}) }
    let nums: s = [1, 2, 3]
    nums
}
", vec![]).await;
    assert!(result.is_ok(), "Array schema binding should work: {:?}", result);
}

#[tokio::test]
async fn schema_corner_empty_object() {
    // Case 3: Empty object schema
    let result = run(
"workflow f() -> Schema {
    let s: Schema = js { ({\"type\":\"object\",\"properties\":{}}) }
    let val: s = { x = 1 }
    val
}
", vec![]).await;
    assert!(result.is_ok(), "Empty schema should accept any record: {:?}", result);
}

#[tokio::test]
async fn schema_corner_nested_objects() {
    // Case 4: Nested object schema with chained field access
    let result = run(
"workflow f() -> Schema {
    let s: Schema = js { ({\"type\":\"object\",\"properties\":{\"addr\":{\"type\":\"object\",\"properties\":{\"city\":{\"type\":\"string\"}}}}}) }
    let p: s = { addr = { city = \"NYC\" } }
    p.addr.city
}
", vec![]).await;
    assert!(result.is_ok(), "Nested schema field access should work: {:?}", result);
}

#[tokio::test]
async fn schema_corner_equality_comparison() {
    // Case 5: Equality on schema-typed values
    let result = run(
"workflow f() -> Bool {
    let s: Schema = js { ({\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"integer\"}}}) }
    let a: s = { x = 1 }
    let b: s = { x = 1 }
    a == b
}
", vec![]).await;
    assert!(result.is_ok(), "Schema value comparison should work: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::Bool(true));
}

#[tokio::test]
async fn schema_corner_shadowing() {
    // Case 6: Schema variable shadowing — second schema wins
    let result = run(
"workflow f() -> String {
    let s: Schema = js { ({\"type\":\"object\",\"properties\":{\"x\":{\"type\":\"integer\"}}}) }
    let s: Schema = js { ({\"type\":\"object\",\"properties\":{\"y\":{\"type\":\"string\"}}}) }
    let val: s = { y = \"hello\" }
    val.y
}
", vec![]).await;
    assert!(result.is_ok(), "Schema shadowing should use latest: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::String("hello".into()));
}

#[tokio::test]
async fn schema_corner_non_object_string() {
    // Case 7: Non-object schema (string type)
    let result = run(
"workflow f() -> String {
    let s: Schema = js { ({\"type\":\"string\"}) }
    let val: s = \"hello\"
    val
}
", vec![]).await;
    assert!(result.is_ok(), "String schema should work: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::String("hello".into()));
}

#[tokio::test]
async fn schema_corner_while_condition() {
    // Case 10: Schema-typed var used as while condition
    let result = run(
"workflow f() -> Bool {
    let s: Schema = js { ({\"type\":\"boolean\"}) }
    var flag: s = true
    while (flag) {
        flag = false
    }
    flag
}
", vec![]).await;
    assert!(result.is_ok(), "Schema bool in while should work: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::Bool(false));
}

#[tokio::test]
async fn schema_corner_for_loop_over_schema_array() {
    // Case 9: Schema array used in for loop
    let result = run(
"workflow f() -> Schema {
    let s: Schema = js { ({\"type\":\"array\",\"items\":{\"type\":\"integer\"}}) }
    let nums: s = [1, 2, 3]
    for n in nums {
        user \"{n}\"
    }
    nums
}
", vec!["".to_string(), "".to_string(), "".to_string()]).await;
    assert!(result.is_ok(), "For loop over schema array should work: {:?}", result);
}

// ─── Rich string interpolation ────────────────────────────────────────

#[tokio::test]
async fn interp_field_access() {
    let result = run_ok(
"workflow f() -> String {
    let person = { name = \"Alice\", age = 30 }
    user \"Hello {person.name}!\"
}
", vec!["input".to_string()]).await;
    // The user prompt should contain "Hello Alice!"
    // But we can only verify the return value (user's input)
    assert_eq!(result, JsonValue::String("input".into()));
}

#[tokio::test]
async fn interp_index_access() {
    let result = run_ok(
"workflow f() -> String {
    let items = [\"first\", \"second\", \"third\"]
    user \"Item: {items[0]}\"
}
", vec!["ok".to_string()]).await;
    assert_eq!(result, JsonValue::String("ok".into()));
}

#[tokio::test]
async fn interp_js_backtick() {
    let result = run_ok(
"workflow f() -> String {
    let x: Size = js 10
    user \"Result: `x * 2`\"
}
", vec!["ok".to_string()]).await;
    assert_eq!(result, JsonValue::String("ok".into()));
}

#[tokio::test]
async fn interp_tool_with_field_access() {
    // Tool prompt with {record.field} interpolation
    let result = run_ok(
"workflow f() -> String {
    let config = { model = \"gpt-4\", temp = 0 }
    let r: String = tool \"Use model {config.model}\"
    r
}
", vec![]).await;
    // Without copilot, returns placeholder containing the interpolated prompt
    let s = result.as_str().unwrap();
    assert!(s.contains("gpt-4"), "Expected 'gpt-4' in tool result, got: {s}");
}

#[tokio::test]
async fn interp_nested_field() {
    let result = run_ok(
"workflow f() -> String {
    let data = { person = { profile = { name = \"Bob\" } } }
    user \"Name: {data.person.profile.name}\"
}
", vec!["ok".to_string()]).await;
    assert_eq!(result, JsonValue::String("ok".into()));
}

#[tokio::test]
async fn interp_mixed_hadl_and_js() {
    let result = run_ok(
"workflow f() -> String {
    let person = { name = \"Eve\", age = 25 }
    user \"Hi {person.name}, double age: `25 * 2`\"
}
", vec!["ok".to_string()]).await;
    assert_eq!(result, JsonValue::String("ok".into()));
}

// ─── First-class workflow eval ────────────────────────────────────────

#[tokio::test]
async fn eval_workflow_from_json() {
    // Create a workflow AST as JSON via js, then eval it
    let result = run(
"workflow f() -> String {
    let wf: (String -> String) = js {
        ({
            \"pragmas\": [],
            \"declarations\": [{
                \"Workflow\": {
                    \"name\": { \"name\": \"greet\", \"span\": { \"start\": 0, \"end\": 0 } },
                    \"params\": [{
                        \"name\": { \"name\": \"name\", \"span\": { \"start\": 0, \"end\": 0 } },
                        \"ty\": \"String\"
                    }],
                    \"ret_type\": \"String\",
                    \"body\": { \"Var\": { \"name\": \"name\", \"span\": { \"start\": 0, \"end\": 0 } } }
                }
            }]
        })
    }
    eval wf(\"World\")
}
", vec![]).await;
    assert!(result.is_ok(), "eval workflow should work: {:?}", result);
    assert_eq!(result.unwrap(), JsonValue::String("World".into()));
}

#[tokio::test]
async fn eval_workflow_no_args() {
    // Eval a workflow that takes no parameters and returns a string literal.
    // Uses Schema type annotation to bypass the Arrow type-checker's 1-arg requirement.
    let result = run_ok(
r#"workflow main() -> String {
    let wf: Schema = js {
        ({
            "pragmas": [],
            "declarations": [{
                "Workflow": {
                    "name": { "name": "noop", "span": { "start": 0, "end": 0 } },
                    "params": [],
                    "ret_type": "String",
                    "body": { "StringLit": { "value": "hello", "span": { "start": 0, "end": 0 }, "parts": [] } }
                }
            }]
        })
    }
    eval wf()
}
"#, vec![]).await;
    assert_eq!(result, JsonValue::String("hello".into()));
}

#[tokio::test]
async fn eval_workflow_multiple_args() {
    // Eval a workflow that takes two parameters and returns the second one.
    // Uses Schema type to allow multiple arguments (type-checker enforces single arg
    // for Arrow types). The runtime checks param count matches arg count.
    let result = run_ok(
r#"workflow main() -> String {
    let wf: Schema = js {
        ({
            "pragmas": [],
            "declarations": [{
                "Workflow": {
                    "name": { "name": "pick_second", "span": { "start": 0, "end": 0 } },
                    "params": [
                        { "name": { "name": "a", "span": { "start": 0, "end": 0 } }, "ty": "String" },
                        { "name": { "name": "b", "span": { "start": 0, "end": 0 } }, "ty": "String" }
                    ],
                    "ret_type": "String",
                    "body": { "Var": { "name": "b", "span": { "start": 0, "end": 0 } } }
                }
            }]
        })
    }
    eval wf("first", "second")
}
"#, vec![]).await;
    assert_eq!(result, JsonValue::String("second".into()));
}

#[tokio::test]
async fn eval_workflow_multiple_args_arity_mismatch() {
    // Passing wrong number of args at runtime should produce a clear error.
    let err = run_err(
r#"workflow main() -> String {
    let wf: Schema = js {
        ({
            "pragmas": [],
            "declarations": [{
                "Workflow": {
                    "name": { "name": "one_param", "span": { "start": 0, "end": 0 } },
                    "params": [
                        { "name": { "name": "x", "span": { "start": 0, "end": 0 } }, "ty": "String" }
                    ],
                    "ret_type": "String",
                    "body": { "Var": { "name": "x", "span": { "start": 0, "end": 0 } } }
                }
            }]
        })
    }
    eval wf("a", "b")
}
"#, vec![]).await;
    assert!(err.contains("expected 1 args, got 2"), "should report arity mismatch: {err}");
}

#[tokio::test]
async fn eval_inherits_context() {
    // The evaled workflow body can see variables from the caller's scope.
    // Here the workflow body references 'greeting' which is defined in the caller,
    // NOT passed as a parameter.
    let result = run_ok(
r#"workflow main() -> String {
    let greeting = "Hello"
    let wf: (String -> String) = js {
        ({
            "pragmas": [],
            "declarations": [{
                "Workflow": {
                    "name": { "name": "greet", "span": { "start": 0, "end": 0 } },
                    "params": [{
                        "name": { "name": "name", "span": { "start": 0, "end": 0 } },
                        "ty": "String"
                    }],
                    "ret_type": "String",
                    "body": { "Var": { "name": "greeting", "span": { "start": 0, "end": 0 } } }
                }
            }]
        })
    }
    eval wf("World")
}
"#, vec![]).await;
    // The workflow body returns the caller's 'greeting' variable, not the 'name' parameter.
    assert_eq!(result, JsonValue::String("Hello".into()));
}

#[tokio::test]
async fn eval_type_error_non_function() {
    // eval on a non-function value should fail at type-checking time.
    // 'x' is Size (integer), not a function type (A -> B).
    let err = run_err(
r#"workflow main() -> String {
    let x = 42
    eval x()
}
"#, vec![]).await;
    assert!(
        err.contains("function type (A -> B)"),
        "should report type error for non-function eval: {err}"
    );
}

#[tokio::test]
async fn eval_nested() {
    // Eval a workflow that itself calls eval on another workflow.
    // Both workflows are defined in the caller scope; the outer workflow
    // can see 'inner_wf' because eval runs in the current environment.
    let result = run_ok(
r#"workflow main() -> String {
    let inner_wf: Schema = js {
        ({
            "pragmas": [],
            "declarations": [{
                "Workflow": {
                    "name": { "name": "inner", "span": { "start": 0, "end": 0 } },
                    "params": [],
                    "ret_type": "String",
                    "body": { "StringLit": { "value": "inner_result", "span": { "start": 0, "end": 0 }, "parts": [] } }
                }
            }]
        })
    }
    let outer_wf: Schema = js {
        ({
            "pragmas": [],
            "declarations": [{
                "Workflow": {
                    "name": { "name": "outer", "span": { "start": 0, "end": 0 } },
                    "params": [],
                    "ret_type": "String",
                    "body": {
                        "Eval": {
                            "func": { "Var": { "name": "inner_wf", "span": { "start": 0, "end": 0 } } },
                            "args": []
                        }
                    }
                }
            }]
        })
    }
    eval outer_wf()
}
"#, vec![]).await;
    assert_eq!(result, JsonValue::String("inner_result".into()));
}
