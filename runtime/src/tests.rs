//! Unit tests for the HADL interpreter.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value as JsonValue;
use tokio::sync::mpsc;

use types::{RuntimeError, RuntimeEvent, Value};

use super::*;

struct MockInput(Vec<String>);

#[async_trait]
impl InputProvider for MockInput {
    async fn prompt(&self, _msg: &str) -> Result<String, RuntimeError> {
        Ok(self.0.first().cloned().unwrap_or_default())
    }
}

fn make_ctx(inputs: Vec<String>) -> InterpreterContext<MockInput> {
    InterpreterContext {
        input_provider: Arc::new(MockInput(inputs)),
        copilot_client: None,
        policy_validator: None,
        event_tx: None,
    }
}

fn parse_program(src: &str) -> Program {
    syntax::parse_program(src).expect("parse failed")
}

#[tokio::test]
async fn eval_string_lit() {
    let prog = parse_program(r#"workflow f() -> String { "hello" }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("hello".into()));
}

#[tokio::test]
async fn eval_size_lit() {
    let prog = parse_program(r#"workflow f() -> Size { 42 }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number(42.into()));
}

#[tokio::test]
async fn eval_bool_lit() {
    let prog = parse_program(r#"workflow f() -> Bool { true }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Bool(true));
}

#[tokio::test]
async fn eval_let_and_var() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let x = "hello"
            x
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("hello".into()));
}

#[tokio::test]
async fn eval_mutable_assign() {
    let prog = parse_program(r#"
        workflow f() -> String {
            var x = "hello"
            x = "world"
            x
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("world".into()));
}

#[tokio::test]
async fn eval_if_else() {
    let prog = parse_program(r#"
        workflow f() -> String {
            if (true) { "yes" } else { "no" }
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("yes".into()));
}

#[tokio::test]
async fn eval_while() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            var i = 0
            while (i < 3) {
                i = 3
            }
            i
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number(3.into()));
}

#[tokio::test]
async fn eval_for() {
    let prog = parse_program(r#"
        workflow f() -> [Size] {
            let items = [1, 2, 3]
            for x in items { x }
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Array(vec![
        JsonValue::Number(1.into()),
        JsonValue::Number(2.into()),
        JsonValue::Number(3.into()),
    ]));
}

#[tokio::test]
async fn eval_record() {
    let prog = parse_program(r#"
        workflow f() -> { name: String, age: Size } {
            { name = "Alice", age = 30 }
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result["name"], JsonValue::String("Alice".into()));
    assert_eq!(result["age"], JsonValue::Number(30.into()));
}

#[tokio::test]
async fn eval_field_access() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let r = { name = "Alice", age = 30 }
            r.name
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("Alice".into()));
}

#[tokio::test]
async fn eval_index() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            let arr = [10, 20, 30]
            arr[1]
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number(20.into()));
}

#[tokio::test]
async fn eval_comparisons() {
    let prog = parse_program(r#"
        workflow f() -> Bool { 1 == 1 }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    assert_eq!(interp.run(&prog, &HashMap::new()).await.unwrap(), JsonValue::Bool(true));
}

#[tokio::test]
async fn eval_user_prompt() {
    let prog = parse_program(r#"
        workflow f() -> String {
            user "What is your name?"
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec!["Alice".into()]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("Alice".into()));
}

#[tokio::test]
async fn eval_interpolation() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let name = "world"
            user "Hello {name}!"
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec!["ok".into()]));
    // Just check it doesn't crash — the prompt should be "Hello world!"
    let _ = interp.run(&prog, &HashMap::new()).await.unwrap();
}

#[tokio::test]
async fn eval_record_update() {
    let prog = parse_program(r#"
        workflow f() -> { name: String, age: Size } {
            let r = { name = "Alice", age = 30 }
            { r | name = "Bob" }
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result["name"], JsonValue::String("Bob".into()));
    assert_eq!(result["age"], JsonValue::Number(30.into()));
}

#[tokio::test]
async fn eval_seq() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            "ignored"
            42
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number(42.into()));
}

// --- Tool / Agent fallback (no copilot client) ---

#[tokio::test]
async fn tool_fallback_without_client() {
    let prog = parse_program(r#"workflow f() -> String { tool "do something" }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("[tool result for: do something]".into()));
}

#[tokio::test]
async fn agent_fallback_without_client() {
    let prog = parse_program(r#"workflow f() -> String { agent "plan a trip" }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("[agent result for: plan a trip]".into()));
}

#[tokio::test]
async fn tool_with_interpolation() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let name = "rust"
            tool "search for {name}"
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("[tool result for: search for rust]".into()));
}

// --- Event emission ---

#[tokio::test]
async fn events_emitted_during_run() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let ctx = InterpreterContext {
        input_provider: Arc::new(MockInput(vec!["alice".into()])),
        copilot_client: None,
        policy_validator: None,
        event_tx: Some(tx),
    };
    let prog = parse_program(r#"
        workflow greet() -> String {
            let name = user "your name?"
            tool "greet {name}"
        }
    "#);
    let mut interp = Interpreter::new(ctx);
    let _ = interp.run(&prog, &HashMap::new()).await.unwrap();

    let mut events = Vec::new();
    while let Ok(e) = rx.try_recv() {
        events.push(e);
    }

    // Should have: Started, WorkflowEntered, UserPrompt, UserInput, ToolExecuting, ToolComplete, Completed
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::Started)));
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::WorkflowEntered(_))));
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::UserPrompt(_))));
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::ToolExecuting(d) if d.contains("alice"))));
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::Completed(_))));
}

// --- Policy enforcement ---

#[tokio::test]
async fn no_policy_allows_tool() {
    // With no policy validator, tools should execute normally
    let prog = parse_program(r#"workflow f() -> String { tool "allowed" }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn policy_deny_produces_error() {
    use policy::{PolicySpec, Policy, Effect, PrincipalPattern, ActionPattern, ResourcePattern};
    // Create a policy that forbids all ExecutePlugin actions
    let spec = PolicySpec {
        version: "1.0".into(),
        policies: vec![
            Policy {
                id: "deny-all-tools".into(),
                description: "deny everything".into(),
                effect: Effect::Forbid,
                principal: PrincipalPattern::Any,
                action: ActionPattern::Any,
                resource: ResourcePattern::Any,
                conditions: vec![],
            },
        ],
        enforcement: Default::default(),
    };
    let validator = Arc::new(CedarValidator::new(spec).unwrap());

    let ctx = InterpreterContext {
        input_provider: Arc::new(MockInput(vec![])),
        copilot_client: None,
        policy_validator: Some(validator),
        event_tx: None,
    };
    let prog = parse_program(r#"workflow f() -> String { tool "forbidden" }"#);
    let mut interp = Interpreter::new(ctx);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::PolicyViolation(_)));
}

// --- Error variants ---

#[tokio::test]
async fn undefined_variable_error() {
    let prog = parse_program(r#"workflow f() -> String { x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(matches!(result, Err(InterpreterError::UndefinedVariable(_))));
}

#[tokio::test]
async fn assign_to_immutable_error() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let x = "a"
            x = "b"
            x
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(matches!(result, Err(InterpreterError::AssignToImmutable(_))));
}

#[tokio::test]
async fn no_workflow_error() {
    let prog = parse_program(r#"type Foo = { x: String }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(matches!(result, Err(InterpreterError::NoWorkflow)));
}

#[tokio::test]
async fn js_vars_persist() {
    let prog = parse_program(r#"
workflow f() -> Size {
    let x: Size = js 10
    let y: Size = js x + 5
    y
}
"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    // JS numbers may be returned as integer or float representation
    assert_eq!(result.as_f64().unwrap(), 15.0);
}

// --- JavaScript error handling ---

#[tokio::test]
async fn js_nan_error() {
    let prog = parse_program(r#"workflow f() -> Size { let x: Size = js 0/0 ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("NaN"));
}

#[tokio::test]
async fn js_infinity_error() {
    let prog = parse_program(r#"workflow f() -> Size { let x: Size = js 1/0 ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("Infinity"));
}

#[tokio::test]
async fn js_negative_infinity_error() {
    let prog = parse_program(r#"workflow f() -> Size { let x: Size = js -1/0 ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("Infinity"));
}

#[tokio::test]
async fn js_function_error() {
    let prog = parse_program(r#"workflow f() -> String { let x = js (function(){}) ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("function"));
}

#[tokio::test]
async fn js_symbol_error() {
    let prog = parse_program(r#"workflow f() -> String { let x = js Symbol("s") ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("Symbol"));
}

#[tokio::test]
async fn js_syntax_error_includes_code() {
    let prog = parse_program(r#"workflow f() -> Size { let x: Size = js @@@ ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    // The error message should include the failing JS code
    assert!(err.to_string().contains("@@@"));
}

#[tokio::test]
async fn js_valid_number_ok() {
    let prog = parse_program(r#"workflow f() -> Size { let x: Size = js 2 + 3 ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    // JS numbers may be returned as integer or float representation
    assert_eq!(result.as_f64().unwrap(), 5.0);
}

#[tokio::test]
async fn js_writeback_mutable() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            var x: Size = 5
            let _: Size = js x = 10
            x
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::from(10));
}

#[tokio::test]
async fn js_writeback_immutable_unchanged() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            let x: Size = 5
            let _: Size = js x = 99
            x
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::from(5));
}

// --- Field / index assignment tests ---

#[tokio::test]
async fn eval_field_assign() {
    let prog = parse_program(r#"
        workflow f() -> String {
            var person = { name = "John" }
            person.name = "Jane"
            person.name
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("Jane".into()));
}

#[tokio::test]
async fn eval_index_assign() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            var arr = [1, 2, 3]
            arr[0] = 42
            arr[0]
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number(42.into()));
}

#[tokio::test]
async fn eval_nested_field_assign() {
    let prog = parse_program(r#"
        workflow f() -> String {
            var person = { name = "John", address = { city = "SF" } }
            person.address.city = "NYC"
            person.address.city
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("NYC".into()));
}

#[tokio::test]
async fn eval_mixed_field_index_assign() {
    let prog = parse_program(r#"
        workflow f() -> String {
            var data = { items = ["a", "b", "c"] }
            data.items[1] = "z"
            data.items[1]
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("z".into()));
}

#[tokio::test]
async fn eval_field_assign_preserves_other_fields() {
    let prog = parse_program(r#"
        workflow f() -> { name: String, age: Size } {
            var person = { name = "John", age = 30 }
            person.name = "Jane"
            person
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result["name"], JsonValue::String("Jane".into()));
    assert_eq!(result["age"], JsonValue::Number(30.into()));
}

#[tokio::test]
async fn eval_index_assign_preserves_other_elements() {
    let prog = parse_program(r#"
        workflow f() -> [Size] {
            var arr = [10, 20, 30]
            arr[1] = 99
            arr
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Array(vec![
        JsonValue::Number(10.into()),
        JsonValue::Number(99.into()),
        JsonValue::Number(30.into()),
    ]));
}

#[tokio::test]
async fn field_assign_to_immutable_error() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let person = { name = "John" }
            person.name = "Jane"
            person.name
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    match result.unwrap_err() {
        InterpreterError::AssignToImmutable(name) => assert_eq!(name, "person"),
        other => panic!("Expected AssignToImmutable, got: {other:?}"),
    }
}

#[tokio::test]
async fn index_assign_to_immutable_error() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            let arr = [1, 2, 3]
            arr[0] = 42
            arr[0]
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    match result.unwrap_err() {
        InterpreterError::AssignToImmutable(name) => assert_eq!(name, "arr"),
        other => panic!("Expected AssignToImmutable, got: {other:?}"),
    }
}

#[tokio::test]
async fn eval_index_assign_out_of_bounds() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            var arr = [1, 2, 3]
            arr[10] = 42
            arr[0]
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    match result.unwrap_err() {
        InterpreterError::IndexOutOfBounds(i) => assert_eq!(i, 10),
        other => panic!("Expected IndexOutOfBounds, got: {other:?}"),
    }
}
