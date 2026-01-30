# runtime

Execution engine for HADL graphs.

## Overview

This crate provides the runtime that executes HADL graph-based programs, integrating with the Copilot SDK for tool execution. It manages graph traversal, user input, tool invocation, and event streaming.

## Public Exports

```rust
pub use types::RuntimeError;

pub struct HadlRuntime { ... }
pub struct StatefulError { ... }
pub struct StdinInput;
pub trait InputProvider { ... }
```

## Types

| Type | Description |
|------|-------------|
| `HadlRuntime` | Main runtime that executes graph-based programs |
| `RuntimeError` | Errors during execution (re-exported from types) |
| `StatefulError` | Wrapper attaching state context to RuntimeError |
| `StdinInput` | Simple stdin-based input provider |

## Traits

| Trait | Description |
|-------|-------------|
| `InputProvider` | Async trait for providing user input |

## InputProvider Trait

```rust
#[async_trait]
pub trait InputProvider: Send + Sync {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError>;
}
```

## HadlRuntime Methods

```rust
// Construction
HadlRuntime::new(graph: HadlGraph) -> HadlRuntime

// Inspection
runtime.graph() -> &HadlGraph
runtime.current_node() -> Option<NodeIndex>

// Event subscription
runtime.subscribe() -> UnboundedReceiver<RuntimeEvent>

// Execution
runtime.run(&input_provider, &client) -> Result<Value, StatefulError>
```

## StatefulError

Wraps a `RuntimeError` with the state index where it occurred:

```rust
impl StatefulError {
    pub fn new(inner: RuntimeError, state: Option<usize>) -> Self;
    pub fn state(&self) -> Option<usize>;    // State index where error occurred
    pub fn inner(&self) -> &RuntimeError;    // Underlying error
}
```

## RuntimeEvent

Events emitted during execution (subscribe via `runtime.subscribe()`):

| Event | Description |
|-------|-------------|
| `Started` | Runtime started |
| `NodeEntered(NodeIndex)` | Entered a graph node |
| `UserPrompt(String)` | Waiting for user input |
| `UserInput(Value)` | User provided input |
| `ToolExecuting(String)` | Tool execution started |
| `ToolComplete(Value)` | Tool execution completed |
| `ReasoningDelta(String)` | Streaming reasoning from Copilot |
| `Reasoning(String)` | Complete reasoning block |
| `AssistantDelta(String)` | Streaming assistant message |
| `Completed(Value)` | Execution completed successfully |
| `Error(String)` | Error occurred |

## Example

```rust
use runtime::{HadlRuntime, StdinInput, InputProvider};
use graph::HadlGraph;
use copilot_sdk::Client;

let graph = build_graph();
let mut runtime = HadlRuntime::new(graph);

// Subscribe to events
let mut events = runtime.subscribe();

// Create Copilot client
let client = Client::builder().use_stdio(true).build()?;
client.start().await?;

// Run with stdin input
let input_provider = StdinInput;
let result = runtime.run(&input_provider, &client).await?;

client.stop().await?;
```

## Custom Input Providers

Implement `InputProvider` for custom input sources:

```rust
struct MyInputProvider { /* ... */ }

#[async_trait]
impl InputProvider for MyInputProvider {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        // Custom input logic
        Ok("user response".to_string())
    }
}
```

## Execution Flow

1. `run()` finds the start node (no incoming edges)
2. For each node:
   - **User nodes**: Call `input_provider.prompt()`, validate input, emit events
   - **Tool nodes**: Create Copilot session, send prompt, stream reasoning/results
3. Follow `Edge::Ok` or `Edge::Err` based on result
4. Return final `Value` or `StatefulError`

## Testing

```bash
cargo test -p runtime
```
