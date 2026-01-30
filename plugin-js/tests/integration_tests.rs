//! Integration tests for plugin-js with full graph execution.
//!
//! These tests create deterministic graphs using JavaScript plugins,
//! execute them, and verify the final results.

use graph::{Arg, Edge, EdgeKind, HadlGraph, SchemaType};
use plugin::PluginManager;
use plugin_js::JsPlugin;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;
use types::{RuntimeEvent, Value};

/// Execute a graph with only plugin nodes (no Copilot SDK needed).
/// This is a simplified executor for testing plugin chains.
async fn execute_plugin_graph(
    graph: &HadlGraph,
    manager: &PluginManager,
) -> Result<Value, String> {
    let mut current = graph.start_node().ok_or("No start node")?;
    // Store results keyed by node index for edge binding resolution
    let mut node_results: HashMap<usize, Value> = HashMap::new();

    loop {
        let state = graph.get_state(current).ok_or("Invalid node")?;

        match state {
            graph::State::Plugin {
                plugin_type,
                command,
                inputs: _,
                output,
            } => {
                // Build named inputs from incoming edges
                let mut named_inputs: HashMap<String, Value> = HashMap::new();
                for (source, edge) in graph.incoming_edges(current) {
                    if let Some(result) = node_results.get(&source.index()) {
                        named_inputs.insert(edge.binding.clone(), result.clone());
                    }
                }

                // Create a channel for plugin events (ignored in tests)
                let (tx, _rx) = mpsc::unbounded_channel::<RuntimeEvent>();

                let result = manager
                    .execute(plugin_type, command, &named_inputs, output, tx)
                    .await
                    .map_err(|e| e.to_string())?;

                // Store result keyed by node index
                node_results.insert(current.index(), result.clone());

                // Follow Ok edge or return if terminal
                if graph.is_end_node(current) {
                    return Ok(result);
                }

                current = graph
                    .follow_edge(current, EdgeKind::Ok)
                    .ok_or("No Ok edge from node")?;
            }
            _ => return Err(format!("Unsupported state type for testing: {:?}", state)),
        }
    }
}

fn create_plugin_manager() -> PluginManager {
    let mut manager = PluginManager::new();
    manager.register(Arc::new(JsPlugin::new()));
    manager
}

#[tokio::test]
async fn test_simple_computation_chain() {
    // Graph: () => 5, then (prev) => 2*prev, then (prev) => prev + 1
    // Expected: 2*5 + 1 = 11

    let mut graph = HadlGraph::new();

    // Node 0: Return constant 5 (entry node, no inputs)
    let n0 = graph.add_plugin("javascript", "5", vec![], SchemaType::integer());

    // Node 1: Double the previous result (access via prev variable)
    let n1 = graph.add_plugin(
        "javascript",
        "prev * 2",
        vec![Arg::new("prev", SchemaType::integer())],
        SchemaType::integer(),
    );

    // Node 2: Add 1 to the previous result (access via prev variable)
    let n2 = graph.add_plugin(
        "javascript",
        "prev + 1",
        vec![Arg::new("prev", SchemaType::integer())],
        SchemaType::integer(),
    );

    graph.connect(n0, n1, Edge::ok("prev"));
    graph.connect(n1, n2, Edge::ok("prev"));

    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_ok(), "Execution failed: {:?}", result);
    let value = result.unwrap();
    assert_eq!(value.inner(), &serde_json::json!(11));
}

#[tokio::test]
async fn test_string_transformation_chain() {
    // Graph: () => "hello", then (s) => s.toUpperCase(), then (s) => s + "!"
    // Expected: "HELLO!"

    let mut graph = HadlGraph::new();

    let n0 = graph.add_plugin("javascript", "'hello'", vec![], SchemaType::string());
    let n1 = graph.add_plugin(
        "javascript",
        "s.toUpperCase()",
        vec![Arg::new("s", SchemaType::string())],
        SchemaType::string(),
    );
    let n2 = graph.add_plugin(
        "javascript",
        "s + '!'",
        vec![Arg::new("s", SchemaType::string())],
        SchemaType::string(),
    );

    graph.connect(n0, n1, Edge::ok("s"));
    graph.connect(n1, n2, Edge::ok("s"));

    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_ok());
    assert_eq!(result.unwrap().inner(), &serde_json::json!("HELLO!"));
}

#[tokio::test]
async fn test_object_transformation() {
    // Graph: Create object, then transform it
    // Expected: { name: "ALICE", age: 31 }

    let mut graph = HadlGraph::new();

    let n0 = graph.add_plugin(
        "javascript",
        "({ name: 'alice', age: 30 })",
        vec![],
        SchemaType::object(std::collections::HashMap::new()),
    );

    let n1 = graph.add_plugin(
        "javascript",
        "({ name: obj.name.toUpperCase(), age: obj.age + 1 })",
        vec![Arg::new("obj", SchemaType::object(std::collections::HashMap::new()))],
        SchemaType::object(std::collections::HashMap::new()),
    );

    graph.connect(n0, n1, Edge::ok("obj"));

    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_ok());
    let value = result.unwrap();
    assert_eq!(value.inner().get("name"), Some(&serde_json::json!("ALICE")));
    assert_eq!(value.inner().get("age"), Some(&serde_json::json!(31)));
}

#[tokio::test]
async fn test_array_operations() {
    // Graph: Create array, then sum, then double
    // [1, 2, 3, 4] => sum=10 => 20

    let mut graph = HadlGraph::new();

    let n0 = graph.add_plugin(
        "javascript",
        "[1, 2, 3, 4]",
        vec![],
        SchemaType::array(SchemaType::integer()),
    );
    let n1 = graph.add_plugin(
        "javascript",
        "arr.reduce((a, b) => a + b, 0)",
        vec![Arg::new("arr", SchemaType::array(SchemaType::integer()))],
        SchemaType::integer(),
    );
    let n2 = graph.add_plugin(
        "javascript",
        "num * 2",
        vec![Arg::new("num", SchemaType::integer())],
        SchemaType::integer(),
    );

    graph.connect(n0, n1, Edge::ok("arr"));
    graph.connect(n1, n2, Edge::ok("num"));

    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_ok());
    assert_eq!(result.unwrap().inner(), &serde_json::json!(20));
}

#[tokio::test]
async fn test_single_node_graph() {
    // Graph with just one node
    let mut graph = HadlGraph::new();
    graph.add_plugin("javascript", "42", vec![], SchemaType::integer());

    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_ok());
    assert_eq!(result.unwrap().inner(), &serde_json::json!(42));
}

#[tokio::test]
async fn test_fibonacci_step() {
    // Simulate one fibonacci step: (a, b) => (b, a+b)
    // Start with (1, 1) => (1, 2)

    let mut graph = HadlGraph::new();

    let n0 = graph.add_plugin(
        "javascript",
        "({ a: 1, b: 1 })",
        vec![],
        SchemaType::object(std::collections::HashMap::new()),
    );

    let n1 = graph.add_plugin(
        "javascript",
        "({ a: fib.b, b: fib.a + fib.b })",
        vec![Arg::new("fib", SchemaType::object(std::collections::HashMap::new()))],
        SchemaType::object(std::collections::HashMap::new()),
    );

    graph.connect(n0, n1, Edge::ok("fib"));

    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_ok());
    let value = result.unwrap();
    assert_eq!(value.inner().get("a"), Some(&serde_json::json!(1)));
    assert_eq!(value.inner().get("b"), Some(&serde_json::json!(2)));
}

#[tokio::test]
async fn test_graph_serialization_roundtrip() {
    // Create graph, serialize to JSON, deserialize, and execute

    let mut graph = HadlGraph::new();
    let n0 = graph.add_plugin("javascript", "10", vec![], SchemaType::integer());
    let n1 = graph.add_plugin(
        "javascript",
        "x * 3",
        vec![Arg::new("x", SchemaType::integer())],
        SchemaType::integer(),
    );
    graph.connect(n0, n1, Edge::ok("x"));

    // Serialize
    let json = serde_json::to_string(&graph).expect("Serialization failed");

    // Deserialize
    let parsed: HadlGraph = serde_json::from_str(&json).expect("Deserialization failed");

    // Execute
    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&parsed, &manager).await;

    assert!(result.is_ok());
    assert_eq!(result.unwrap().inner(), &serde_json::json!(30));
}

#[tokio::test]
async fn test_plugin_not_found_error() {
    let mut graph = HadlGraph::new();
    graph.add_plugin("nonexistent_plugin", "code", vec![], SchemaType::string());

    let manager = create_plugin_manager(); // Only has "javascript"
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Plugin not found"));
}

#[tokio::test]
async fn test_javascript_error_handling() {
    let mut graph = HadlGraph::new();
    graph.add_plugin(
        "javascript",
        "throw new Error('test error')",
        vec![],
        SchemaType::string(),
    );

    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn test_schema_validation_in_chain() {
    // First node returns string, second expects integer - should fail
    let mut graph = HadlGraph::new();

    let n0 = graph.add_plugin("javascript", "'not a number'", vec![], SchemaType::string());
    // This plugin returns a string but schema expects integer
    let n1 = graph.add_plugin(
        "javascript",
        "val",
        vec![Arg::new("val", SchemaType::string())],
        SchemaType::integer(),
    );

    graph.connect(n0, n1, Edge::ok("val"));

    let manager = create_plugin_manager();
    let result = execute_plugin_graph(&graph, &manager).await;

    assert!(result.is_err());
}
