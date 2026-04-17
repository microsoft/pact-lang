//! Unit tests for the HADL interpreter.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value as JsonValue;

use types::RuntimeError;

use super::*;

struct MockComm(Vec<String>);

#[async_trait]
impl UserComm for MockComm {
    fn send(&self, _agent_id: &str, _event: types::RuntimeEvent) {}
    async fn recv(&self) -> Result<String, RuntimeError> {
        Ok(self.0.first().cloned().unwrap_or_default())
    }
}

fn make_ctx(inputs: Vec<String>) -> InterpreterContext<MockComm> {
    InterpreterContext {
        comm: Arc::new(MockComm(inputs)),
        copilot_client: None,
    }
}

fn parse_program(src: &str) -> Program {
    syntax::parse_program(src).expect("parse failed")
}

#[tokio::test]
async fn eval_string_lit() {
    let prog = parse_program(r#"workflow f() -> String { "hello" }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("hello".into()));
}

#[tokio::test]
async fn eval_number_lit() {
    let prog = parse_program(r#"workflow f() -> Number { 42 }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number(42.into()));
}

#[tokio::test]
async fn eval_negative_number_lit() {
    let prog = parse_program(r#"workflow f() -> Number { -7 }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number((-7i64).into()));
}

#[tokio::test]
async fn eval_fractional_number_lit() {
    let prog = parse_program(r#"workflow f() -> Number { 3.14 }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result.as_f64(), Some(3.14));
}

#[tokio::test]
async fn eval_exponent_number_lit() {
    let prog = parse_program(r#"workflow f() -> Number { 2.5e3 }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    // 2.5e3 = 2500 — integer-valued, stored as integer.
    assert_eq!(result, JsonValue::Number(2500i64.into()));
}

#[tokio::test]
async fn eval_leading_dot_number_lit() {
    let prog = parse_program(r#"workflow f() -> Number { .5 }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result.as_f64(), Some(0.5));
}

#[tokio::test]
async fn eval_js_fractional_result() {
    // JS produces a truly fractional number; stored as f64 in JSON.
    let prog = parse_program("workflow f() -> Number {\n  js 1 / 4\n}");
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result.as_f64(), Some(0.25));
}

#[tokio::test]
async fn eval_js_negative_result() {
    let prog = parse_program("workflow f() -> Number {\n  js -2 * 3\n}");
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number((-6i64).into()));
}

#[tokio::test]
async fn eval_bool_lit() {
    let prog = parse_program(r#"workflow f() -> Bool { true }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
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
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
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
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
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
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("yes".into()));
}

#[tokio::test]
async fn eval_while() {
    let prog = parse_program(r#"
        workflow f() -> Number {
            var i = 0
            while (i < 3) {
                i = 3
            }
            i
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number(3.into()));
}

#[tokio::test]
async fn eval_comparisons() {
    let prog = parse_program(r#"
        workflow f() -> Bool { 1 == 1 }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    assert_eq!(interp.run(&prog, &HashMap::new()).await.unwrap(), JsonValue::Bool(true));
}

#[tokio::test]
async fn eval_ask_prompt() {
    let prog = parse_program(r#"
        workflow f() -> String {
            ask "What is your name?"
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec!["Alice".into()]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("Alice".into()));
}

#[tokio::test]
async fn eval_seq() {
    let prog = parse_program(r#"
        workflow f() -> Number {
            "ignored"
            42
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Number(42.into()));
}

// --- Tool / Agent fallback (no copilot client) ---

#[tokio::test]
async fn tool_fallback_without_client() {
    let prog = parse_program(r#"workflow f() -> String { tool "do something" }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("[tool result for: do something]".into()));
}

#[tokio::test]
async fn agent_fallback_without_client() {
    let prog = parse_program(r#"workflow f() -> String { agent "plan a trip" }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("[agent result for: plan a trip]".into()));
}

#[tokio::test]
async fn tool_with_interpolation() {
    let prog = parse_program("
        workflow f() -> String {
            let name = \"rust\"
            tool \"search for `name`\"
        }
    ");
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::String("[tool result for: search for rust]".into()));
}

// --- Event emission ---

// MockCommCollector collects events for verification
struct MockCommCollector {
    events: std::sync::Mutex<Vec<types::RuntimeEvent>>,
    inputs: Vec<String>,
}

#[async_trait]
impl UserComm for MockCommCollector {
    fn send(&self, _agent_id: &str, event: types::RuntimeEvent) {
        self.events.lock().unwrap().push(event);
    }
    async fn recv(&self) -> Result<String, types::RuntimeError> {
        Ok(self.inputs.first().cloned().unwrap_or_default())
    }
}

#[tokio::test]
async fn events_emitted_during_run() {
    let comm = Arc::new(MockCommCollector {
        events: std::sync::Mutex::new(Vec::new()),
        inputs: vec!["alice".into()],
    });
    let ctx = InterpreterContext {
        comm: comm.clone(),
        copilot_client: None,
    };
    let prog = parse_program("
        workflow greet() -> String {
            let name = ask \"your name?\"
            tool \"greet `name`\"
        }
    ");
    let mut interp = Interpreter::new(ctx, None);
    let _ = interp.run(&prog, &HashMap::new()).await.unwrap();

    let events = comm.events.lock().unwrap();

    // Should have: Started, WorkflowEntered, UserPrompt, UserInput, ToolExecuting, ToolComplete, Completed
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::Started)));
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::WorkflowEntered(_))));
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::UserPrompt(_))));
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::ToolExecuting(d) if d.contains("alice"))));
    assert!(events.iter().any(|e| matches!(e, RuntimeEvent::Completed(_))));
}

// --- Policy enforcement ---

#[tokio::test]
async fn eval_say_prints_message() {
    let prog = parse_program(r#"
        workflow f() -> () {
            say "hello world"
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::Null);
}

#[tokio::test]
async fn say_does_not_block_on_input() {
    // say with empty inputs should not fail — it never reads.
    let prog = parse_program(r#"
        workflow f() -> () {
            say "one"
            say "two"
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    interp.run(&prog, &HashMap::new()).await.unwrap();
}

#[tokio::test]
async fn say_emits_say_event_with_interpolation() {
    let comm = Arc::new(MockCommCollector {
        events: std::sync::Mutex::new(Vec::new()),
        inputs: vec!["Alice".into()],
    });
    let ctx = InterpreterContext {
        comm: comm.clone(),
        copilot_client: None,
    };
    let prog = parse_program(r#"
        workflow f() -> () {
            let name = ask "name?"
            say "Hello, `name`"
        }
    "#);
    let mut interp = Interpreter::new(ctx, None);
    interp.run(&prog, &HashMap::new()).await.unwrap();

    let events = comm.events.lock().unwrap();
    assert!(
        events.iter().any(|e| matches!(e, RuntimeEvent::Say(m) if m == "Hello, Alice")),
        "expected RuntimeEvent::Say(\"Hello, Alice\"); got {events:?}"
    );
}

#[tokio::test]
async fn no_policy_allows_tool() {
    // With no policy validator, tools should execute normally
    let prog = parse_program(r#"workflow f() -> String { tool "allowed" }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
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
    let validator = CedarValidator::new(spec).unwrap();

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let prog = parse_program(r#"workflow f() -> String { tool "forbidden" }"#);
    let mut interp = Interpreter::new(ctx, Some(validator));
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::PolicyViolation(_)));
}

// --- Error variants ---

#[tokio::test]
async fn undefined_variable_error() {
    let prog = parse_program(r#"workflow f() -> String { x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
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
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(matches!(result, Err(InterpreterError::AssignToImmutable(_))));
}

#[tokio::test]
async fn no_workflow_error() {
    let prog = parse_program(r#"type Foo = Schema"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(matches!(result, Err(InterpreterError::NoWorkflow)));
}

#[tokio::test]
async fn js_vars_persist() {
    let prog = parse_program(r#"
workflow f() -> Number {
    let x: Number = js 10
    let y: Number = js x + 5
    y
}
"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    // JS numbers may be returned as integer or float representation
    assert_eq!(result.as_f64().unwrap(), 15.0);
}

// --- JavaScript error handling ---

#[tokio::test]
async fn js_nan_error() {
    let prog = parse_program(r#"workflow f() -> Number { let x: Number = js 0/0 ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("NaN"));
}

#[tokio::test]
async fn js_infinity_error() {
    let prog = parse_program(r#"workflow f() -> Number { let x: Number = js 1/0 ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("Infinity"));
}

#[tokio::test]
async fn js_negative_infinity_error() {
    let prog = parse_program(r#"workflow f() -> Number { let x: Number = js -1/0 ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("Infinity"));
}

#[tokio::test]
async fn js_function_error() {
    let prog = parse_program(r#"workflow f() -> String { let x = js (function(){}) ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("function"));
}

#[tokio::test]
async fn js_symbol_error() {
    let prog = parse_program(r#"workflow f() -> String { let x = js Symbol("s") ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    assert!(err.to_string().contains("Symbol"));
}

#[tokio::test]
async fn js_syntax_error_includes_code() {
    let prog = parse_program(r#"workflow f() -> Number { let x: Number = js @@@ ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await;
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::JsError(_)));
    // The error message should include the failing JS code
    assert!(err.to_string().contains("@@@"));
}

#[tokio::test]
async fn js_valid_number_ok() {
    let prog = parse_program(r#"workflow f() -> Number { let x: Number = js 2 + 3 ; x }"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    // JS numbers may be returned as integer or float representation
    assert_eq!(result.as_f64().unwrap(), 5.0);
}

#[tokio::test]
async fn js_writeback_mutable() {
    let prog = parse_program(r#"
        workflow f() -> Number {
            var x: Number = 5
            let _: Number = js x = 10
            x
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::from(10));
}

#[tokio::test]
async fn js_writeback_immutable_unchanged() {
    let prog = parse_program(r#"
        workflow f() -> Number {
            let x: Number = 5
            let _: Number = js x = 99
            x
        }
    "#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    assert_eq!(result, JsonValue::from(5));
}

// --- Gradual policy typing ---

#[tokio::test]
async fn gradual_policy_installs_and_blocks() {
    // Tool mock returns a valid PolicySpec JSON with a forbid rule,
    // then subsequent tool calls are checked against it.
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all-default",
                "description": "baseline permit",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "forbid-analyst-salary",
                "description": "block analyst from salary data",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [
                    { "type": "file_matches", "pattern": "salary" }
                ]
            }
        ],
        "enforcement": { "mode": "strict", "fail_fast": true, "default_effect": "forbid" }
    });

    // Test at the interpreter API level:
    // 1. Create an interpreter with no policy
    // 2. Install a gradual policy
    // 3. Verify subsequent check_policy calls respect it

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    // Directly test install_gradual_policy
    let result = interp.install_gradual_policy("rules", policy_json.clone(), &[]).await;
    assert!(result.is_ok(), "Policy should install successfully");

    // Now check_policy should allow analyst on public data
    let ok = interp.check_policy("analyst", "Query public stats");
    assert!(ok.is_ok(), "Analyst should access public data");

    // But block analyst on salary data
    let blocked = interp.check_policy("analyst", "Query salary database");
    assert!(blocked.is_err(), "Analyst should be blocked from salary data");
    let err = blocked.unwrap_err();
    assert!(matches!(err, InterpreterError::PolicyViolation(_)));
}

#[tokio::test]
async fn gradual_policy_merges_with_existing() {
    use policy::{PolicySpec, Policy, Effect, PrincipalPattern, ActionPattern, ResourcePattern};

    // Start with a static policy that forbids "hacker" from everything
    let static_spec = PolicySpec {
        version: "1.0".to_string(),
        policies: vec![
            Policy {
                id: "permit-all-default".into(),
                description: "baseline".into(),
                effect: Effect::Permit,
                principal: PrincipalPattern::Any,
                action: ActionPattern::Any,
                resource: ResourcePattern::Any,
                conditions: vec![],
            },
            Policy {
                id: "forbid-hacker".into(),
                description: "block hacker".into(),
                effect: Effect::Forbid,
                principal: PrincipalPattern::Role { name: "hacker".into() },
                action: ActionPattern::Any,
                resource: ResourcePattern::Any,
                conditions: vec![],
            },
        ],
        enforcement: Default::default(),
    };
    let validator = CedarValidator::new(static_spec).unwrap();

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, Some(validator));

    // Hacker is blocked by static policy
    assert!(interp.check_policy("hacker", "anything").is_err());

    // Analyst is allowed (no restriction)
    assert!(interp.check_policy("analyst", "Query salary").is_ok());

    // Now install a gradual policy that restricts analyst from salary
    let gradual_policy = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "forbid-analyst-salary",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [{ "type": "file_matches", "pattern": "salary" }]
            }
        ]
    });

    let result = interp.install_gradual_policy("rules", gradual_policy, &[]).await;
    assert!(result.is_ok(), "Gradual policy should install: {:?}", result.err());

    // Hacker still blocked (static forbid persists after merge)
    assert!(interp.check_policy("hacker", "anything").is_err());

    // Analyst now blocked from salary (gradual forbid)
    assert!(interp.check_policy("analyst", "Query salary data").is_err());

    // Analyst still allowed for non-salary queries
    assert!(interp.check_policy("analyst", "Query public stats").is_ok());
}

#[tokio::test]
async fn gradual_policy_invalid_json_returns_error() {
    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    // Try installing garbage JSON as a policy
    let result = interp.install_gradual_policy("bad", serde_json::json!("not a policy"), &[]).await;
    assert!(result.is_err());
    assert!(matches!(result.unwrap_err(), InterpreterError::PolicyError(_)));
}

#[tokio::test]
async fn dynamic_principal_resolution() {
    // Test that `as role` where role is a variable works
    let prog = parse_program(r#"
workflow f() -> String {
    let role = "tester"
    tool "do something" as role
}
"#);
    let mut interp = Interpreter::new(make_ctx(vec![]), None);
    let result = interp.run(&prog, &HashMap::new()).await.unwrap();
    // In mock mode, tool returns "[tool result for: do something]"
    assert!(result.as_str().unwrap().contains("tool result for"));
}

#[tokio::test]
async fn parse_policy_type_annotation() {
    // Verify that `Policy` parses as a type annotation and typechecks
    let src = r#"
workflow f() -> String {
    let rules: Policy = tool "generate policy"
    "done"
}
"#;
    let program = syntax::parse_program(src).expect("should parse Policy type");
    // Type-check should pass (tool is an oracle, Policy is a valid type)
    assert!(syntax::check_program(&program).is_ok(), "Policy type should typecheck");
}

// --- Enforce expression ---

#[tokio::test]
async fn enforce_parses_and_typechecks() {
    let src = r#"
workflow f() -> String {
    let rules: Policy = tool "generate policy"
    enforce rules
    "done"
}
"#;
    let program = syntax::parse_program(src).expect("should parse enforce");
    assert!(syntax::check_program(&program).is_ok(), "enforce should typecheck");
}

#[tokio::test]
async fn enforce_non_policy_fails_typecheck() {
    let src = r#"
workflow f() -> String {
    let x = "not a policy"
    enforce x
    "done"
}
"#;
    let program = syntax::parse_program(src).expect("should parse");
    assert!(syntax::check_program(&program).is_err(), "enforce on String should fail typecheck");
}

#[tokio::test]
async fn enforce_installs_and_blocks() {
    // Directly test enforce_gradual_policy
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all-default",
                "description": "baseline permit",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "forbid-analyst-salary",
                "description": "block analyst from salary data",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [
                    { "type": "file_matches", "pattern": "salary" }
                ]
            }
        ],
        "enforcement": { "mode": "strict", "fail_fast": true, "default_effect": "forbid" }
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    // Bind the policy variable so enforce can find it
    interp.env.bind("rules".into(), policy_json.clone(), false);
    interp.env.set_is_policy("rules", true);

    let result = interp.enforce_gradual_policy("rules", policy_json, &[]).await;
    assert!(result.is_ok(), "enforce should succeed: {:?}", result.err());

    // Analyst allowed on public data
    assert!(interp.check_policy("analyst", "Query public stats").is_ok());

    // Analyst blocked on salary
    let blocked = interp.check_policy("analyst", "Query salary database");
    assert!(blocked.is_err());
    assert!(matches!(blocked.unwrap_err(), InterpreterError::PolicyViolation(_)));
}

// --- Deny-all guard ---

#[tokio::test]
async fn enforce_rejects_deny_all() {
    let deny_all_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "blanket-deny",
                "effect": "forbid",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            }
        ]
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    interp.env.bind("rules".into(), deny_all_json.clone(), false);
    interp.env.set_is_policy("rules", true);

    let result = interp.enforce_gradual_policy("rules", deny_all_json, &[]).await;
    assert!(result.is_err(), "deny-all should be rejected");
    let err = result.unwrap_err();
    assert!(matches!(err, InterpreterError::PolicyError(_)));
    assert!(err.to_string().contains("blanket deny-all"));
}

#[tokio::test]
async fn enforce_allows_conditioned_forbid_any() {
    // A forbid(any, any, any) WITH conditions is NOT a deny-all — it's scoped
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "forbid-salary-for-all",
                "effect": "forbid",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" },
                "conditions": [{ "type": "file_matches", "pattern": "salary" }]
            }
        ]
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    interp.env.bind("rules".into(), policy_json.clone(), false);
    interp.env.set_is_policy("rules", true);

    let result = interp.enforce_gradual_policy("rules", policy_json, &[]).await;
    assert!(result.is_ok(), "conditioned forbid should be allowed: {:?}", result.err());
}

// --- Action validation ---

#[tokio::test]
async fn enforce_normalizes_unknown_action() {
    // normalize() forces all action types to Any, so non-standard action types
    // (like "delete_database") are silently fixed instead of rejected.
    let bad_action_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "forbid-delete",
                "effect": "forbid",
                "principal": { "type": "any" },
                "action": { "type": "action_type", "action": "delete_database" },
                "resource": { "type": "any" }
            }
        ]
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    interp.env.bind("rules".into(), bad_action_json.clone(), false);
    interp.env.set_is_policy("rules", true);

    // Should succeed — normalize keeps the action type as-is (no conditions
    // to provide specificity, so forcing to Any would create a deny-all).
    // The forbid rule installs but is inert: "delete_database" never matches
    // ExecuteTool at runtime.
    let result = interp.enforce_gradual_policy("rules", bad_action_json, &[]).await;
    assert!(result.is_ok(), "policy with non-standard action should install: {:?}", result.err());
}

// --- Scoped principal validation ---

#[tokio::test]
async fn enforce_rejects_unknown_principal_literal() {
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "forbid-analyst-salary",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [{ "type": "file_matches", "pattern": "salary" }]
            }
        ]
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    interp.env.bind("rules".into(), policy_json.clone(), false);
    interp.env.set_is_policy("rules", true);

    // Build remaining expressions with an `as "superadmin"` clause — not in the policy
    let remaining = vec![
        Expr::Tool {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "do something".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            }),
            principal: Some(PrincipalRef::Lit(syntax::LitStr {
                value: "superadmin".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            })),
        },
    ];

    let result = interp.enforce_gradual_policy("rules", policy_json, &remaining).await;
    assert!(result.is_err(), "unknown principal 'superadmin' should be rejected");
    let err = result.unwrap_err();
    assert!(err.to_string().contains("superadmin"));
    assert!(err.to_string().contains("not defined"));
}

#[tokio::test]
async fn enforce_allows_known_principal_literal() {
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "forbid-analyst-salary",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [{ "type": "file_matches", "pattern": "salary" }]
            }
        ]
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    interp.env.bind("rules".into(), policy_json.clone(), false);
    interp.env.set_is_policy("rules", true);

    // "analyst" is defined in the policy — should pass
    let remaining = vec![
        Expr::Tool {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "do something".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            }),
            principal: Some(PrincipalRef::Lit(syntax::LitStr {
                value: "analyst".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            })),
        },
    ];

    let result = interp.enforce_gradual_policy("rules", policy_json, &remaining).await;
    assert!(result.is_ok(), "known principal 'analyst' should pass: {:?}", result.err());
}

#[tokio::test]
async fn enforce_skips_unresolved_variable_principal() {
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "restrict-analyst",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [{ "type": "file_matches", "pattern": "salary" }]
            }
        ]
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    interp.env.bind("rules".into(), policy_json.clone(), false);
    interp.env.set_is_policy("rules", true);
    // Note: `role` is NOT bound in the environment — simulates unassigned variable

    let remaining = vec![
        Expr::Tool {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "do something".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            }),
            principal: Some(PrincipalRef::Var(syntax::Ident {
                name: "role".into(),
                span: syntax::Span::dummy(),
            })),
        },
    ];

    let result = interp.enforce_gradual_policy("rules", policy_json, &remaining).await;
    assert!(result.is_ok(), "unresolved variable principal should be skipped: {:?}", result.err());
}

#[tokio::test]
async fn enforce_rejects_resolved_variable_with_unknown_principal() {
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "restrict-analyst",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [{ "type": "file_matches", "pattern": "salary" }]
            }
        ]
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    interp.env.bind("rules".into(), policy_json.clone(), false);
    interp.env.set_is_policy("rules", true);
    // `role` IS bound and equals "hacker" — not in the policy
    interp.env.bind("role".into(), JsonValue::String("hacker".into()), false);

    let remaining = vec![
        Expr::Tool {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "do something".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            }),
            principal: Some(PrincipalRef::Var(syntax::Ident {
                name: "role".into(),
                span: syntax::Span::dummy(),
            })),
        },
    ];

    let result = interp.enforce_gradual_policy("rules", policy_json, &remaining).await;
    assert!(result.is_err(), "resolved variable 'hacker' should be rejected");
    assert!(result.unwrap_err().to_string().contains("hacker"));
}

#[tokio::test]
async fn enforce_scoped_stops_at_next_enforce() {
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "restrict-analyst",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [{ "type": "file_matches", "pattern": "salary" }]
            }
        ]
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    interp.env.bind("rules".into(), policy_json.clone(), false);
    interp.env.set_is_policy("rules", true);

    // The remaining expressions have:
    // 1. A tool call with `as "analyst"` (valid — in this policy)
    // 2. An enforce of another policy variable
    // 3. A tool call with `as "superadmin"` (after the next enforce — should NOT be checked)
    let remaining = vec![
        Expr::Tool {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "query data".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            }),
            principal: Some(PrincipalRef::Lit(syntax::LitStr {
                value: "analyst".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            })),
        },
        Expr::Enforce {
            policy: syntax::Ident {
                name: "next_rules".into(),
                span: syntax::Span::dummy(),
            },
        },
        Expr::Tool {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "admin action".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            }),
            principal: Some(PrincipalRef::Lit(syntax::LitStr {
                value: "superadmin".into(),
                span: syntax::Span::dummy(),
                parts: vec![],
            })),
        },
    ];

    // Should pass — "superadmin" is after the next enforce so it's out of scope
    let result = interp.enforce_gradual_policy("rules", policy_json, &remaining).await;
    assert!(result.is_ok(), "principals after next enforce should not be checked: {:?}", result.err());
}

// --- Policy not auto-installed on Let ---

#[tokio::test]
async fn policy_let_does_not_auto_install() {
    // A Policy-typed let binding should NOT automatically install the policy.
    // Only `enforce` should do that.
    let policy_json = serde_json::json!({
        "version": "1.0",
        "policies": [
            {
                "id": "permit-all",
                "effect": "permit",
                "principal": { "type": "any" },
                "action": { "type": "any" },
                "resource": { "type": "any" }
            },
            {
                "id": "forbid-analyst-salary",
                "effect": "forbid",
                "principal": { "type": "role", "name": "analyst" },
                "action": { "type": "execute_tool" },
                "resource": { "type": "any" },
                "conditions": [{ "type": "file_matches", "pattern": "salary" }]
            }
        ],
        "enforcement": { "mode": "strict", "fail_fast": true, "default_effect": "forbid" }
    });

    let ctx = InterpreterContext {
        comm: Arc::new(MockComm(vec![])),
        copilot_client: None,
    };
    let mut interp = Interpreter::new(ctx, None);

    // Simulate what happens during Let: bind and mark as policy
    interp.env.bind("rules".into(), policy_json, false);
    interp.env.set_is_policy("rules", true);

    // Without enforce, the policy validator should still be None
    assert!(interp.check_policy("analyst", "Query salary database").is_ok(),
        "without enforce, policy should not be active");
}

