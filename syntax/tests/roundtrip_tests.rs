//! Round-trip tests: .hadl → AST → JSON → AST → JSON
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

    // Parse .hadl → AST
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

#[test] fn roundtrip_hello() { roundtrip("hello.hadl"); }
#[test] fn roundtrip_schema() { roundtrip("schema.hadl"); }
#[test] fn roundtrip_architect() { roundtrip("architect.hadl"); }
#[test] fn roundtrip_parallel() { roundtrip("parallel.hadl"); }
#[test] fn roundtrip_loop_demo() { roundtrip("loop_demo.hadl"); }
#[test] fn roundtrip_permissions() { roundtrip("permissions.hadl"); }
#[test] fn roundtrip_policy_demo() { roundtrip("policy_demo.hadl"); }
#[test] fn roundtrip_code_review() { roundtrip("code_review.hadl"); }
#[test] fn roundtrip_research() { roundtrip("research.hadl"); }
#[test] fn roundtrip_ralph() { roundtrip("ralph.hadl"); }
#[test] fn roundtrip_planner() { roundtrip("planner.hadl"); }
#[test] fn roundtrip_js_demo() { roundtrip("js_demo.hadl"); }
#[test] fn roundtrip_live_demo() { roundtrip("live_demo.hadl"); }
#[test] fn roundtrip_schema_demo() { roundtrip("schema_demo.hadl"); }
#[test] fn roundtrip_booking() { roundtrip("booking.hadl"); }
#[test] fn roundtrip_car_advisor() { roundtrip("car_advisor.hadl"); }
#[test] fn roundtrip_data_access() { roundtrip("data_access.hadl"); }
#[test] fn roundtrip_library() { roundtrip("library.hadl"); }
#[test] fn roundtrip_vacation() { roundtrip("vacation.hadl"); }

// ---------------------------------------------------------------------------
// JSON format documentation test
// ---------------------------------------------------------------------------

#[test]
fn print_workflow_json_format() {
    let source = r#"
workflow greet(name: String) -> String {
    user "Hello {name}"
}
"#;
    let program = parse_program(source).unwrap();
    let json = serde_json::to_string_pretty(&program).unwrap();
    println!("Workflow JSON format:\n{}", json);
    // Just verify it parses — the printed output documents the format
    let _: Program = serde_json::from_str(&json).unwrap();
}
