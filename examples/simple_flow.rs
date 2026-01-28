//! Simple flow example demonstrating HADL graph construction and execution.
//!
//! This example creates a 3-node graph:
//! 1. User node: asks what schema to build
//! 2. Tool node: creates the schema via Copilot
//! 3. User node: asks for confirmation (loops back on rejection)
//!
//! Run with: cargo run --example simple_flow

use hadl::{Edge, HadlGraph, HadlRuntime, StdinInput};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("HADL Simple Flow Example");
    println!("========================\n");

    // Build example graph
    let mut graph = HadlGraph::new();

    // Node 1: Ask user what schema to build
    let s1 = graph.add_user(
        "What data schema are we building today?",
        json!({"type": "string"}),
    );

    // Node 2: Tool to create the schema
    let s2 = graph.add_tool(
        "Create a JSON schema based on the user's description",
        json!({"type": "object"}),
    );

    // Node 3: Ask user if the result is acceptable
    let s3 = graph.add_user(
        "Does this schema look ok? (yes/no)",
        json!({"type": "boolean"}),
    );

    // Connect the nodes
    graph.connect(s1, s2, Edge::Ok);  // After user input, go to tool
    graph.connect(s2, s3, Edge::Ok);  // After tool completes, ask for confirmation
    graph.connect(s3, s2, Edge::Err); // If user says no, regenerate

    println!("Graph created with {} nodes and {} edges\n", 
             graph.node_count(), 
             graph.edge_count());

    // Create runtime
    let mut runtime = HadlRuntime::new(graph);

    // Create Copilot client
    let client = copilot_sdk::Client::builder()
        .use_stdio(true)
        .build()?;
    
    println!("Starting Copilot client...");
    client.start().await?;

    // Run with stdin input provider
    let input_provider = StdinInput;
    
    println!("Running graph...\n");
    match runtime.run(&input_provider, &client).await {
        Ok(result) => {
            println!("\n✅ Graph completed successfully!");
            println!("Final result: {}", result);
        }
        Err(e) => {
            eprintln!("\n❌ Graph execution failed: {}", e);
        }
    }

    client.stop().await?;
    Ok(())
}
