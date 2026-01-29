# HADL - Hierarchical Agent Dataflow Language

A runtime system for executing agentic programs represented as directed graphs, built on top of [copilot-sdk-rust](https://github.com/copilot-community-sdk/copilot-sdk-rust).

## Overview

HADL provides:
- **Graph-based program representation** using petgraph
- **Two node types**: User (prompt with JSON schema validation) and Tool (Copilot SDK integration)
- **Edge-based control flow**: Ok/Err edges for success and error paths
- **Strongly-typed JSON Schema ADT** with validation and subtyping
- **Value newtype** for type-safe JSON values flowing between states
- **TUI Dashboard**: Real-time visualization with ratatui showing graph, reasoning, and interactive prompt

## Workspace Structure

| Crate | Description |
|-------|-------------|
| `types` | Core types: `SchemaType`, `Value`, `State`, `Edge`, errors, events |
| `graph` | Graph data structure for HADL programs |
| `runtime` | Execution engine with Copilot SDK integration |
| `dashboard` | Terminal UI for visualization |
| `cli` | Command-line interface |

## Quick Start

```rust
use graph::{HadlGraph, Edge, SchemaType};
use types::schema::meta_schema;

let mut graph = HadlGraph::new();

// User provides description
let s1 = graph.add_user(
    "What data schema are we building today?",
    SchemaType::string(),
);

// Tool creates a JSON Schema (validated against meta_schema)
let s2 = graph.add_tool(
    "Create a JSON schema for the user's data structure",
    meta_schema(),
);

// User confirms or provides feedback
let s3 = graph.add_user(
    "Does this look ok? (yes to confirm, or provide feedback)",
    SchemaType::string(),
);

graph.connect(s1, s2, Edge::Ok);
graph.connect(s2, s3, Edge::Ok);
graph.connect(s3, s2, Edge::Err);  // Loop back on rejection
```

## Type System

### SchemaType

A strongly-typed ADT for JSON Schema (subset of draft 2020-12):

| Variant | Description |
|---------|-------------|
| `Null` | Null type |
| `Boolean` | Boolean type |
| `Integer { minimum, maximum }` | Integer with optional constraints |
| `Number { minimum, maximum }` | Number with optional constraints |
| `String { min_length, max_length, pattern }` | String with optional constraints |
| `Array { items, min_items, max_items }` | Array with item schema |
| `Object { properties }` | Object with typed properties |
| `Ref` | Recursive self-reference (`$ref`) |
| `Enum(Vec<String>)` | Enumeration of allowed values |

### Value

A newtype wrapper around `serde_json::Value` for type-safe JSON values:

```rust
use types::{Value, SchemaType, HasSchema};

let value = Value::string("hello");
let schema = SchemaType::string();

// Validate against schema
assert!(value.validate(&schema).is_ok());

// Infer schema from value
let inferred = value.infer().unwrap();
assert!(matches!(inferred, SchemaType::String { .. }));
```

### HasSchema Trait

Types that can be validated and have their schema inferred:

```rust
pub trait HasSchema: Serialize + Deserialize {
    fn validate(&self, schema: &SchemaType) -> Result<(), ValidationError>;
    fn infer(&self) -> Result<SchemaType, InferenceError>;
}
```

Implemented by `Value` and `SchemaType`.

### Subtyping

`SchemaType` implements `PartialOrd` for subtyping:
- `Integer ≤ Number`
- Width subtyping: `{a, b} ≤ {a}` (more fields = more specific)
- Depth subtyping: covariant on property types
- Array covariance: `Array<T> ≤ Array<U>` if `T ≤ U`

## Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                           cli                                    │
│  ┌─────────────────┐    ┌──────────────────┐                    │
│  │ TuiInputProvider│◄───│ HadlRuntime      │                    │
│  │ (impl InputProv)│    │                  │                    │
│  └────────┬────────┘    │ ┌──────────────┐ │                    │
│           │             │ │ HadlGraph    │ │                    │
│   channels│             │ │ ┌──────────┐ │ │                    │
│           ▼             │ │ │State enum│ │ │                    │
│  ┌─────────────────┐    │ │ │User/Tool │ │ │ ──RuntimeEvent──►  │
│  │ HadlDashboard   │◄───┼─┤ └──────────┘ │ │                    │
│  │                 │    │ │ ┌──────────┐ │ │                    │
│  │ ┌─────────────┐ │    │ │ │Edge enum │ │ │                    │
│  │ │DashboardState│    │ │ │ Ok/Err   │ │ │                    │
│  │ └─────────────┘ │    │ │ └──────────┘ │ │                    │
│  └─────────────────┘    │ └──────────────┘ │                    │
│                         └──────────────────┘                    │
│                                  │                               │
│                                  ▼                               │
│                         ┌──────────────────┐                    │
│                         │ Copilot SDK      │                    │
│                         │ (Client, Session)│                    │
│                         └──────────────────┘                    │
└─────────────────────────────────────────────────────────────────┘
```

## Data Flow

1. **Graph Construction**: `HadlGraph` built with `State` nodes and `Edge` connections
2. **Runtime Execution**: `HadlRuntime.run()` traverses graph, executes states
3. **User States**: Call `InputProvider.prompt()` → validate with `Value::validate()` → return `Edge::Ok`/`Edge::Err`
4. **Tool States**: Create Copilot session → execute → stream `RuntimeEvent`s
5. **Dashboard Updates**: `HadlDashboard.handle_event()` updates `DashboardState`
6. **TUI Rendering**: `HadlDashboard.draw()` renders graph + reasoning + prompt

## TUI Layout

```
┌─────────────────┬─────────────────┐
│  Graph          │ Train-of-Thought│
│  (force-directed│ (scrolling log) │
│  layout, cyclic │                 │
│  supported)     │                 │
├─────────────────┴─────────────────┤
│  Interactive Prompt (full width)  │
└───────────────────────────────────┘
```

## Testing

```bash
# Run all tests (170 tests)
cargo test

# Run with coverage
cargo tarpaulin --out Html

# Current coverage: ~49%
```

## Dependencies

- **petgraph** - Graph data structure
- **ratatui** - Terminal UI framework
- **ascii-petgraph** - ASCII graph rendering
- **copilot-sdk** - Copilot integration
- **serde/serde_json** - JSON serialization
- **tokio** - Async runtime
- **thiserror** - Error handling
- **codespan-reporting** - Diagnostic reporting

## License

MIT
