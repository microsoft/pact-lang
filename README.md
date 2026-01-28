# HADL - Hierarchical Agent Dataflow Language

A runtime system for executing agentic programs represented as directed graphs, built on top of [copilot-sdk-rust](https://github.com/copilot-community-sdk/copilot-sdk-rust).

## Overview

HADL provides:
- **Graph-based program representation** using petgraph
- **Two node types**: User (prompt with JSON schema validation) and Tool (Copilot SDK integration)
- **Edge-based control flow**: Ok/Err edges for success and error paths
- **TUI Dashboard**: Real-time visualization with ratatui showing graph, reasoning, and interactive prompt

## Quick Start

```rust
use hadl::{Edge, HadlGraph, HadlRuntime};
use serde_json::json;

let mut graph = HadlGraph::new();

let s1 = graph.add_user("What data schema are we building today?", json!({"type": "string"}));
let s2 = graph.add_tool("Create a schema for the user's prompt", json!({"type": "object"}));
let s3 = graph.add_user("Does this look ok?", json!({"type": "boolean"}));

graph.connect(s1, s2, Edge::Ok);
graph.connect(s2, s3, Edge::Ok);
graph.connect(s3, s2, Edge::Err);  // Loop back on rejection
```

## Architecture

### Module: `graph.rs`

| Type | Kind | Description |
|------|------|-------------|
| **`State`** | enum | Node state in the graph |
| ↳ `User { prompt, schema }` | variant | Prompts user for input, validates against JSON schema |
| ↳ `Tool { description, schema }` | variant | Invokes Copilot SDK tool with description and output schema |
| **`Edge`** | enum | Edge types representing execution outcomes |
| ↳ `Ok` | variant | Success path - continue to next state |
| ↳ `Err` | variant | Error/rejection path - leads to recovery |
| **`HadlGraph`** | struct | Directed graph representing a HADL program |

### Module: `runtime.rs`

| Type | Kind | Description |
|------|------|-------------|
| **`RuntimeError`** | enum | Errors during execution |
| ↳ `NoStartNode` | variant | Graph has no entry point |
| ↳ `InvalidNode` | variant | Invalid node index |
| ↳ `SchemaValidation(String)` | variant | JSON schema validation failed |
| ↳ `CopilotSdk(CopilotError)` | variant | Copilot SDK error |
| ↳ `Json(serde_json::Error)` | variant | JSON parsing error |
| **`RuntimeEvent`** | enum | Events emitted to dashboard |
| ↳ `Started` | variant | Runtime began execution |
| ↳ `NodeEntered(NodeIndex)` | variant | Moved to a new node |
| ↳ `UserPrompt(String)` | variant | Waiting for user input |
| ↳ `UserInput(JsonValue)` | variant | User provided input |
| ↳ `ToolExecuting(String)` | variant | Tool is running |
| ↳ `ToolComplete(JsonValue)` | variant | Tool finished |
| ↳ `ReasoningDelta(String)` | variant | Streaming reasoning token |
| ↳ `Reasoning(String)` | variant | Complete reasoning block |
| ↳ `AssistantDelta(String)` | variant | Streaming assistant message |
| ↳ `Completed(JsonValue)` | variant | Execution finished |
| ↳ `Error(String)` | variant | Error occurred |
| **`InputProvider`** | trait | Async trait for user input |
| **`StdinInput`** | struct | Simple stdin implementation of InputProvider |
| **`HadlRuntime`** | struct | Executes graph-based programs |

### Module: `dashboard.rs`

| Type | Kind | Description |
|------|------|-------------|
| **`DashboardState`** | struct | UI state for rendering |
| **`HadlDashboard`** | struct | TUI for visualization and interaction |

### Module: `main.rs`

| Type | Kind | Description |
|------|------|-------------|
| **`TuiInputProvider`** | struct | Channel-based InputProvider for TUI |

## Relationships Diagram

```
┌─────────────────────────────────────────────────────────────────┐
│                           main.rs                                │
│  ┌─────────────────┐    ┌──────────────────┐                    │
│  │ TuiInputProvider│◄───│ HadlRuntime      │                    │
│  │ (impl InputProv)│    │                  │                    │
│  └────────┬────────┘    │ ┌──────────────┐ │                    │
│           │             │ │ HadlGraph    │ │                    │
│   channels│             │ │ ┌──────────┐ │ │                    │
│           ▼             │ │ │State enum│ │ │                    │
│  ┌─────────────────┐    │ │ │User/Tool │ │ │                    │
│  │ HadlDashboard   │◄───┼─┤ └──────────┘ │ │ ──RuntimeEvent──►  │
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
3. **User States**: Call `InputProvider.prompt()` → validate → return `Edge::Ok`/`Edge::Err`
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

## Dependencies

- **petgraph** - Graph data structure
- **ratatui** - Terminal UI framework
- **ascii-petgraph** - ASCII graph rendering with force-directed layout (supports cyclic graphs)
- **copilot-sdk** - Copilot integration
- **jsonschema** - JSON schema validation
- **tokio** - Async runtime

## License

MIT
