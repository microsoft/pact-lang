//! Roundtrip tests: verify that `hadl!` codegen preserves program semantics.
//!
//! Strategy: for each test case, we have the same HADL program expressed two ways:
//!   1. Parsed directly at runtime via `syn::parse_str::<Program>()` (no codegen)
//!   2. Constructed at compile time via `hadl!` macro (parse → typecheck → ToTokens → compile)
//!
//! Both are run through the interpreter with the same mock inputs, and the
//! results must be identical. This catches any ToTokens bugs that silently
//! alter the AST structure.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value as JsonValue;

use parser::hadl;
use runtime::{InputProvider, Interpreter, InterpreterContext};
use syntax::Program;
use types::RuntimeError;

// ---------------------------------------------------------------------------
// Test infrastructure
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

/// Run a program through the interpreter and return the result.
async fn run(program: &Program, inputs: Vec<&str>) -> JsonValue {
    Interpreter::new(ctx(inputs)).run(program).await.unwrap()
}

/// Assert that a directly-parsed program and a macro-generated program
/// produce identical interpreter results.
async fn assert_roundtrip(direct: &Program, codegen: &Program, inputs: Vec<&str>) {
    let r1 = run(direct, inputs.clone()).await;
    let r2 = run(codegen, inputs).await;
    assert_eq!(r1, r2, "roundtrip mismatch:\n  direct:  {r1}\n  codegen: {r2}");
}

// ===========================================================================
// Roundtrip tests — one per expression category
// ===========================================================================

#[tokio::test]
async fn roundtrip_string_lit() {
    let direct: Program = syn::parse_str(r#"workflow f() -> String { "hello" }"#).unwrap();
    let codegen = hadl! { workflow f() -> String { "hello" } };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_size_lit() {
    let direct: Program = syn::parse_str(r#"workflow f() -> Size { 42 }"#).unwrap();
    let codegen = hadl! { workflow f() -> Size { 42 } };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_bool_lit() {
    let direct: Program = syn::parse_str(r#"workflow f() -> Bool { false }"#).unwrap();
    let codegen = hadl! { workflow f() -> Bool { false } };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_let_binding() {
    let src = r#"
        workflow f() -> String {
            let x = "world"
            x
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            let x = "world"
            x
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_let_typed() {
    let src = r#"
        workflow f() -> Size {
            let x: Size = 7
            x
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> Size {
            let x: Size = 7
            x
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_var_assign() {
    let src = r#"
        workflow f() -> String {
            var x = "a"
            x = "b"
            x
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            var x = "a"
            x = "b"
            x
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_if_else() {
    let src = r#"
        workflow f() -> String {
            if (true) { "yes" } else { "no" }
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            if (true) { "yes" } else { "no" }
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_if_no_else() {
    let src = r#"
        workflow f() -> Size {
            if (false) { "side effect" }
            99
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> Size {
            if (false) { "side effect" }
            99
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_while() {
    let src = r#"
        workflow f() -> Size {
            var i = 0
            while (i < 3) { i = 3 }
            i
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> Size {
            var i = 0
            while (i < 3) { i = 3 }
            i
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_for() {
    let src = r#"
        workflow f() -> [Size] {
            let items = [1, 2, 3]
            for x in items { x }
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> [Size] {
            let items = [1, 2, 3]
            for x in items { x }
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_record() {
    let src = r#"
        workflow f() -> { name: String, age: Size } {
            { name = "Alice", age = 30 }
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> { name: String, age: Size } {
            { name = "Alice", age = 30 }
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_record_update() {
    let src = r#"
        workflow f() -> { name: String, age: Size } {
            let r = { name = "Alice", age = 30 }
            { r | name = "Bob" }
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> { name: String, age: Size } {
            let r = { name = "Alice", age = 30 }
            { r | name = "Bob" }
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_field_access() {
    let src = r#"
        workflow f() -> String {
            let r = { name = "Alice" }
            r.name
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            let r = { name = "Alice" }
            r.name
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_index() {
    let src = r#"
        workflow f() -> Size {
            let arr = [10, 20, 30]
            arr[1]
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> Size {
            let arr = [10, 20, 30]
            arr[1]
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_comparisons() {
    let src = r#"workflow f() -> Bool { 1 == 1 }"#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! { workflow f() -> Bool { 1 == 1 } };
    assert_roundtrip(&direct, &codegen, vec![]).await;

    let src2 = r#"workflow f() -> Bool { 1 != 2 }"#;
    let direct2: Program = syn::parse_str(src2).unwrap();
    let codegen2 = hadl! { workflow f() -> Bool { 1 != 2 } };
    assert_roundtrip(&direct2, &codegen2, vec![]).await;

    let src3 = r#"workflow f() -> Bool { 3 > 1 }"#;
    let direct3: Program = syn::parse_str(src3).unwrap();
    let codegen3 = hadl! { workflow f() -> Bool { 3 > 1 } };
    assert_roundtrip(&direct3, &codegen3, vec![]).await;

    let src4 = r#"workflow f() -> Bool { 1 <= 5 }"#;
    let direct4: Program = syn::parse_str(src4).unwrap();
    let codegen4 = hadl! { workflow f() -> Bool { 1 <= 5 } };
    assert_roundtrip(&direct4, &codegen4, vec![]).await;
}

#[tokio::test]
async fn roundtrip_user_prompt() {
    let src = r#"
        workflow f() -> String {
            user "What is your name?"
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            user "What is your name?"
        }
    };
    assert_roundtrip(&direct, &codegen, vec!["Alice"]).await;
}

#[tokio::test]
async fn roundtrip_tool_prompt() {
    let src = r#"
        workflow f() -> String {
            tool "do something"
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            tool "do something"
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_agent_prompt() {
    let src = r#"
        workflow f() -> String {
            agent "think about this"
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            agent "think about this"
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_interpolation() {
    let src = r#"
        workflow f() -> String {
            let name = "world"
            user "Hello {name}!"
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            let name = "world"
            user "Hello {name}!"
        }
    };
    assert_roundtrip(&direct, &codegen, vec!["ok"]).await;
}

#[tokio::test]
async fn roundtrip_seq() {
    let src = r#"
        workflow f() -> Size {
            "ignored"
            42
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> Size {
            "ignored"
            42
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_empty_array() {
    let src = r#"
        workflow f() -> [String] {
            let items: [String] = []
            items
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> [String] {
            let items: [String] = []
            items
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_type_decl() {
    let src = r#"
        type Person = { name: String, age: Size }
        workflow f() -> Person {
            { name = "Alice", age = 25 }
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        type Person = { name: String, age: Size }
        workflow f() -> Person {
            { name = "Alice", age = 25 }
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

#[tokio::test]
async fn roundtrip_nested_field_access() {
    let src = r#"
        workflow f() -> String {
            let inner = { city = "NYC" }
            let outer = { person = "Alice", addr = inner }
            outer.addr.city
        }
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
        workflow f() -> String {
            let inner = { city = "NYC" }
            let outer = { person = "Alice", addr = inner }
            outer.addr.city
        }
    };
    assert_roundtrip(&direct, &codegen, vec![]).await;
}

// ===========================================================================
// Complex roundtrip — exercises many features together
// ===========================================================================

#[tokio::test]
async fn roundtrip_complex() {
    let src = r#"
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
    "#;
    let direct: Program = syn::parse_str(src).unwrap();
    let codegen = hadl! {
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
    assert_roundtrip(&direct, &codegen, vec![]).await;
}
