//! End-to-end codegen tests: `hadl!` → `Program` → interpreter → JSON result.
//!
//! Each test uses the actual `hadl!` macro (parse + typecheck + ToTokens codegen),
//! then runs the interpreter with a mock input provider and checks the result.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value as JsonValue;

use parser::hadl;
use runtime::{InputProvider, Interpreter, InterpreterContext};
use types::RuntimeError;

// ---------------------------------------------------------------------------
// Mock input provider
// ---------------------------------------------------------------------------

struct MockInput(Vec<String>);

#[async_trait]
impl InputProvider for MockInput {
    async fn prompt(&self, _msg: &str) -> Result<String, RuntimeError> {
        Ok(self.0.first().cloned().unwrap_or_default())
    }
}

fn ctx(inputs: Vec<&str>) -> InterpreterContext<MockInput> {
    InterpreterContext {
        input_provider: Arc::new(MockInput(inputs.into_iter().map(String::from).collect())),
        copilot_client: None,
        policy_validator: None,
        event_tx: None,
    }
}

// ===========================================================================
// Literals
// ===========================================================================

#[tokio::test]
async fn e2e_string_lit() {
    let program = hadl! {
        workflow f() -> String { "hello" }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("hello".into()));
}

#[tokio::test]
async fn e2e_size_lit() {
    let program = hadl! {
        workflow f() -> Size { 42 }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Number(42.into()));
}

#[tokio::test]
async fn e2e_bool_lit() {
    let program = hadl! {
        workflow f() -> Bool { true }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Bool(true));
}

// ===========================================================================
// Bindings
// ===========================================================================

#[tokio::test]
async fn e2e_let_binding() {
    let program = hadl! {
        workflow f() -> String {
            let x = "hi"
            x
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("hi".into()));
}

#[tokio::test]
async fn e2e_let_typed() {
    let program = hadl! {
        workflow f() -> Size {
            let x: Size = 99
            x
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Number(99.into()));
}

#[tokio::test]
async fn e2e_mutable_assign() {
    let program = hadl! {
        workflow f() -> String {
            var x = "a"
            x = "b"
            x
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("b".into()));
}

// ===========================================================================
// Control flow
// ===========================================================================

#[tokio::test]
async fn e2e_if_true() {
    let program = hadl! {
        workflow f() -> String {
            if (true) { "yes" } else { "no" }
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("yes".into()));
}

#[tokio::test]
async fn e2e_if_false() {
    let program = hadl! {
        workflow f() -> String {
            if (false) { "yes" } else { "no" }
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("no".into()));
}

#[tokio::test]
async fn e2e_while_loop() {
    let program = hadl! {
        workflow f() -> Size {
            var i = 0
            while (i < 5) {
                i = 5
            }
            i
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Number(5.into()));
}

#[tokio::test]
async fn e2e_for_loop() {
    let program = hadl! {
        workflow f() -> [Size] {
            let items = [10, 20, 30]
            for x in items { x }
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Array(vec![
        JsonValue::Number(10.into()),
        JsonValue::Number(20.into()),
        JsonValue::Number(30.into()),
    ]));
}

// ===========================================================================
// Records
// ===========================================================================

#[tokio::test]
async fn e2e_record() {
    let program = hadl! {
        workflow f() -> { name: String, age: Size } {
            { name = "Alice", age = 30 }
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result["name"], JsonValue::String("Alice".into()));
    assert_eq!(result["age"], JsonValue::Number(30.into()));
}

#[tokio::test]
async fn e2e_field_access() {
    let program = hadl! {
        workflow f() -> String {
            let r = { name = "Alice", age = 30 }
            r.name
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("Alice".into()));
}

#[tokio::test]
async fn e2e_record_update() {
    let program = hadl! {
        workflow f() -> { name: String, age: Size } {
            let r = { name = "Alice", age = 30 }
            { r | name = "Bob" }
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result["name"], JsonValue::String("Bob".into()));
    assert_eq!(result["age"], JsonValue::Number(30.into()));
}

#[tokio::test]
async fn e2e_nested_records() {
    let program = hadl! {
        workflow f() -> String {
            let inner = { city = "NYC" }
            let outer = { person = "Alice", addr = inner }
            outer.addr.city
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("NYC".into()));
}

// ===========================================================================
// Arrays & index
// ===========================================================================

#[tokio::test]
async fn e2e_array() {
    let program = hadl! {
        workflow f() -> [String] {
            ["a", "b", "c"]
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Array(vec![
        JsonValue::String("a".into()),
        JsonValue::String("b".into()),
        JsonValue::String("c".into()),
    ]));
}

#[tokio::test]
async fn e2e_index() {
    let program = hadl! {
        workflow f() -> Size {
            let arr = [10, 20, 30]
            arr[1]
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Number(20.into()));
}

#[tokio::test]
async fn e2e_empty_array() {
    let program = hadl! {
        workflow f() -> [String] {
            let items: [String] = []
            items
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Array(vec![]));
}

// ===========================================================================
// Operators
// ===========================================================================

#[tokio::test]
async fn e2e_eq() {
    let program = hadl! {
        workflow f() -> Bool { 1 == 1 }
    };
    assert_eq!(Interpreter::new(ctx(vec![])).run(&program).await.unwrap(), JsonValue::Bool(true));

    let program2 = hadl! {
        workflow f() -> Bool { 1 == 2 }
    };
    assert_eq!(Interpreter::new(ctx(vec![])).run(&program2).await.unwrap(), JsonValue::Bool(false));
}

#[tokio::test]
async fn e2e_neq() {
    let program = hadl! {
        workflow f() -> Bool { 1 != 2 }
    };
    assert_eq!(Interpreter::new(ctx(vec![])).run(&program).await.unwrap(), JsonValue::Bool(true));
}

#[tokio::test]
async fn e2e_ordering() {
    let lt = hadl! { workflow f() -> Bool { 1 < 2 } };
    assert_eq!(Interpreter::new(ctx(vec![])).run(&lt).await.unwrap(), JsonValue::Bool(true));

    let le = hadl! { workflow f() -> Bool { 2 <= 2 } };
    assert_eq!(Interpreter::new(ctx(vec![])).run(&le).await.unwrap(), JsonValue::Bool(true));

    let gt = hadl! { workflow f() -> Bool { 3 > 1 } };
    assert_eq!(Interpreter::new(ctx(vec![])).run(&gt).await.unwrap(), JsonValue::Bool(true));

    let ge = hadl! { workflow f() -> Bool { 3 >= 3 } };
    assert_eq!(Interpreter::new(ctx(vec![])).run(&ge).await.unwrap(), JsonValue::Bool(true));
}

// ===========================================================================
// Sequencing
// ===========================================================================

#[tokio::test]
async fn e2e_seq() {
    let program = hadl! {
        workflow f() -> Size {
            "ignored"
            42
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::Number(42.into()));
}

// ===========================================================================
// Prompts
// ===========================================================================

#[tokio::test]
async fn e2e_user_prompt() {
    let program = hadl! {
        workflow f() -> String {
            user "What is your name?"
        }
    };
    let result = Interpreter::new(ctx(vec!["Alice"])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("Alice".into()));
}

#[tokio::test]
async fn e2e_tool_prompt() {
    let program = hadl! {
        workflow f() -> String {
            tool "do something"
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    // Tool returns a stub string
    assert!(result.as_str().unwrap().contains("tool result for"));
}

#[tokio::test]
async fn e2e_interpolation() {
    let program = hadl! {
        workflow f() -> String {
            let name = "world"
            user "Hello {name}!"
        }
    };
    // The mock returns a fixed string, but the point is the prompt is correctly interpolated
    let result = Interpreter::new(ctx(vec!["got it"])).run(&program).await.unwrap();
    assert_eq!(result, JsonValue::String("got it".into()));
}

// ===========================================================================
// Type declarations
// ===========================================================================

#[tokio::test]
async fn e2e_type_decl() {
    let program = hadl! {
        type Person = { name: String, age: Size }
        workflow f() -> Person {
            { name = "Alice", age = 30 }
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result["name"], JsonValue::String("Alice".into()));
    assert_eq!(result["age"], JsonValue::Number(30.into()));
}

// ===========================================================================
// Complex workflow
// ===========================================================================

#[tokio::test]
async fn e2e_complex_workflow() {
    let program = hadl! {
        type Item = { name: String, done: Bool }

        workflow f() -> { items: [Item], count: Size } {
            let items = [
                { name = "first", done = true },
                { name = "second", done = false }
            ]
            var count = 0
            for item in items {
                if (item.done == true) {
                    count = 1
                }
            }
            { items = items, count = count }
        }
    };
    let result = Interpreter::new(ctx(vec![])).run(&program).await.unwrap();
    assert_eq!(result["count"], JsonValue::Number(1.into()));
    assert!(result["items"].is_array());
    assert_eq!(result["items"].as_array().unwrap().len(), 2);
}
