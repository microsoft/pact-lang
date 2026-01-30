# graph

Graph data structures for HADL programs.

## Overview

This crate provides the intermediate representation (IR) for HADL programs as directed graphs using petgraph. Graphs are serializable to/from JSON for persistence and tooling.

## Public Exports

```rust
// Re-exported from types crate
pub use types::{Edge, SchemaType, State};

// Graph types
pub struct HadlGraph { ... }
pub fn graph_meta_schema() -> SchemaType;
```

## Types

| Type | Description |
|------|-------------|
| `HadlGraph` | A directed graph representing a HADL program |
| `State` | Enum for node states (`User` or `Tool`) |
| `Edge` | Enum for edge types (`Ok` or `Err`) |
| `SchemaType` | Strongly-typed JSON Schema ADT (re-exported from types) |

### State Variants

- **`State::User { prompt, schema }`** — Prompts the user for input and validates against the schema
- **`State::Tool { description, schema }`** — Invokes a tool via Copilot SDK with the given description and output schema

### Edge Variants

- **`Edge::Ok`** — Success path, continue to next state
- **`Edge::Err`** — Error/rejection path, leads to recovery or retry

## HadlGraph Methods

```rust
// Construction
HadlGraph::new() -> HadlGraph
HadlGraph::default() -> HadlGraph
graph.add_user(prompt, schema: SchemaType) -> NodeIndex
graph.add_tool(description, schema: SchemaType) -> NodeIndex
graph.connect(from, to, edge: Edge)

// Traversal
graph.start_node() -> Option<NodeIndex>  // Node with no incoming edges
graph.get_state(node) -> Option<&State>
graph.follow_edge(from, edge_type) -> Option<NodeIndex>
graph.is_end_node(node) -> bool          // Node with no outgoing edges

// Inspection
graph.inner() -> &DiGraph<State, Edge>   // Access underlying petgraph
graph.node_count() -> usize
graph.edge_count() -> usize
```

## HasSchema Implementation

`HadlGraph` implements the `HasSchema` trait:

```rust
// Validate a graph against a schema
graph.validate(&schema)?;

// Infer the graph's schema (returns graph_meta_schema())
let schema = graph.infer()?;
```

## Meta-Schema

Get the schema describing valid `HadlGraph` JSON objects:

```rust
use graph::graph_meta_schema;

let schema = graph_meta_schema();
// Describes: { starting_state?, states: [...], edges: [...] }
```

## JSON Serialization

Graphs serialize to JSON with this structure:

```json
{
  "starting_state": 0,
  "states": [
    { "id": 0, "type": "user", "prompt": "What's your name?", "schema": { "type": "string" } },
    { "id": 1, "type": "tool", "description": "Greet user", "schema": { "type": "object", ... } }
  ],
  "edges": [
    { "from": 0, "to": 1, "edge": "ok" }
  ]
}
```

Load/save graphs:

```rust
use graph::HadlGraph;

// Load from JSON
let graph: HadlGraph = serde_json::from_reader(file)?;

// Save to JSON
serde_json::to_writer_pretty(file, &graph)?;
```

## Example

```rust
use graph::{HadlGraph, Edge, SchemaType};
use std::collections::HashMap;

let mut graph = HadlGraph::new();

// Create schemas using SchemaType
let s1 = graph.add_user("What's your name?", SchemaType::string());

let mut props = HashMap::new();
props.insert("greeting".to_string(), SchemaType::string());
let s2 = graph.add_tool("Greet the user", SchemaType::object(props));

graph.connect(s1, s2, Edge::Ok);

// Traverse
assert_eq!(graph.start_node(), Some(s1));
assert_eq!(graph.follow_edge(s1, Edge::Ok), Some(s2));
assert!(graph.is_end_node(s2));
```

## Testing

```bash
cargo test -p graph
```
