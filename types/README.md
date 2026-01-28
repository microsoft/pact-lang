# types

Common types for HADL runtime and dashboard.

## Overview

This crate defines shared types used across the HADL workspace, including event types for runtime-dashboard communication and JSON utilities.

## Public Interface

### HadlJson

A newtype wrapper around `serde_json::Value` that recursively expands string values containing valid JSON when displayed.

```rust
use types::HadlJson;
use serde_json::json;

let value = json!({"nested": "{\"foo\": \"bar\"}"});
let hadl_json = HadlJson::new(value);

// Display expands nested JSON strings
println!("{}", hadl_json);
// Output:
// {
//   "nested": {
//     "foo": "bar"
//   }
// }
```

| Method | Description |
|--------|-------------|
| `new(value)` | Create from a `serde_json::Value` |
| `inner()` | Get reference to inner value |
| `into_inner()` | Consume and return inner value |
| `pretty()` | Pretty-print with expanded nested JSON |

### Traits

| Trait | Description |
|-------|-------------|
| `Event` | Base trait for all events that can be handled by the dashboard |

```rust
pub trait Event: Send + Clone + std::fmt::Debug {
    /// Returns the node this event relates to, if any.
    fn node(&self) -> Option<NodeIndex> { None }
}
```

### RuntimeEvent

Events emitted during runtime execution.

| Variant | Description |
|---------|-------------|
| `Started` | Runtime began execution |
| `NodeEntered(NodeIndex)` | Moved to a new node |
| `UserPrompt(String)` | Waiting for user input |
| `UserInput(JsonValue)` | User provided input |
| `ToolExecuting(String)` | Tool is running |
| `ToolComplete(JsonValue)` | Tool finished |
| `ReasoningDelta(String)` | Streaming reasoning token |
| `Reasoning(String)` | Complete reasoning block |
| `AssistantDelta(String)` | Streaming assistant message |
| `Completed(JsonValue)` | Execution finished successfully |
| `Error(String)` | Error occurred |

## Example

```rust
use types::{Event, RuntimeEvent, HadlJson};

let event = RuntimeEvent::NodeEntered(node_index);

// Event trait method
if let Some(node) = event.node() {
    println!("Event relates to node {}", node.index());
}

// Pretty-print tool results
if let RuntimeEvent::ToolComplete(result) = event {
    println!("{}", HadlJson::new(result));
}
```
