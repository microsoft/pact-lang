//! Round-trip tests: .pact → AST → JSON → AST → JSON
//!
//! For every example file, we verify that serializing the parsed AST to JSON
//! and deserializing it back yields an identical JSON value (structural
//! equality). This proves the serde representation is lossless.

use syntax::{parse_program, Program};
use serde_json;
use std::fs;

// ---------------------------------------------------------------------------
// Helper
// ---------------------------------------------------------------------------

fn roundtrip(filename: &str) {
    let path = format!("../examples/{}", filename);
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {}", path, e));

    // Parse .pact → AST
    let program = parse_program(&source)
        .unwrap_or_else(|e| panic!("Failed to parse {}: {}", filename, e));

    // AST → JSON
    let json = serde_json::to_value(&program)
        .unwrap_or_else(|e| panic!("Failed to serialize {}: {}", filename, e));

    // JSON → AST
    let restored: Program = serde_json::from_value(json.clone())
        .unwrap_or_else(|e| panic!("Failed to deserialize {}: {}", filename, e));

    // Re-serialize and compare
    let json2 = serde_json::to_value(&restored)
        .unwrap_or_else(|e| panic!("Failed to re-serialize {}: {}", filename, e));

    assert_eq!(json, json2, "Round-trip failed for {}", filename);
}

// ---------------------------------------------------------------------------
// Per-file round-trip tests
// ---------------------------------------------------------------------------

#[test] fn roundtrip_hello() { roundtrip("hello.pact"); }
#[test] fn roundtrip_schema() { roundtrip("schema.pact"); }
#[test] fn roundtrip_architect() { roundtrip("architect.pact"); }
#[test] fn roundtrip_parallel() { roundtrip("parallel.pact"); }
#[test] fn roundtrip_loop_demo() { roundtrip("loop_demo.pact"); }
#[test] fn roundtrip_permissions() { roundtrip("permissions.pact"); }
#[test] fn roundtrip_policy_demo() { roundtrip("policy_demo.pact"); }
#[test] fn roundtrip_code_review() { roundtrip("code_review.pact"); }
#[test] fn roundtrip_research() { roundtrip("research.pact"); }
#[test] fn roundtrip_ralph() { roundtrip("ralph.pact"); }
#[test] fn roundtrip_planner() { roundtrip("planner.pact"); }
#[test] fn roundtrip_js_demo() { roundtrip("js_demo.pact"); }
#[test] fn roundtrip_live_demo() { roundtrip("live_demo.pact"); }
#[test] fn roundtrip_schema_demo() { roundtrip("schema_demo.pact"); }
#[test] fn roundtrip_booking() { roundtrip("booking.pact"); }
#[test] fn roundtrip_car_advisor() { roundtrip("car_advisor.pact"); }
#[test] fn roundtrip_data_access() { roundtrip("data_access.pact"); }
#[test] fn roundtrip_library() { roundtrip("library.pact"); }
#[test] fn roundtrip_vacation() { roundtrip("vacation.pact"); }

// ---------------------------------------------------------------------------
// JSON format documentation test
// ---------------------------------------------------------------------------

#[test]
fn print_workflow_json_format() {
    let source = r#"
workflow greet(name: String) -> String {
    ask "Hello {name}"
}
"#;
    let program = parse_program(source).unwrap();
    let json = serde_json::to_string_pretty(&program).unwrap();
    println!("Workflow JSON format:\n{}", json);
    // Just verify it parses — the printed output documents the format
    let _: Program = serde_json::from_str(&json).unwrap();
}
