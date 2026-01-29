# graph

Core graph data structures for HADL programs.

## Overview

This crate provides the intermediate representation (IR) for HADL programs as directed graphs using petgraph.

## Public Interface

### Types

| Type | Description |
|------|-------------|
| `HadlGraph` | A directed graph representing a HADL program |
| `State` | Enum for node states (`User` or `Tool`) |
| `Edge` | Enum for edge types (`Ok` or `Err`) |
| `SchemaType` | Strongly-typed JSON Schema ADT (re-exported from types crate) |

### State Variants

- **`State::User { prompt, schema }`** — Prompts the user for input and validates against the schema
- **`State::Tool { description, schema }`** — Invokes a tool via Copilot SDK with the given description and output schema

### Edge Variants

- **`Edge::Ok`** — Success path, continue to next state
- **`Edge::Err`** — Error/rejection path, leads to recovery or retry

### HadlGraph Methods

```rust
// Construction
HadlGraph::new() -> HadlGraph
graph.add_user(prompt, schema: SchemaType) -> NodeIndex
graph.add_tool(description, schema: SchemaType) -> NodeIndex
graph.connect(from, to, edge)

// Traversal
graph.start_node() -> Option<NodeIndex>
graph.get_state(node) -> Option<&State>
graph.follow_edge(from, edge_type) -> Option<NodeIndex>
graph.is_end_node(node) -> bool

// Inspection
graph.inner() -> &DiGraph<State, Edge>
graph.node_count() -> usize
graph.edge_count() -> usize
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
```
