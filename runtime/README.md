# runtime

Execution engine for HADL graphs.

## Overview

This crate provides the runtime that executes HADL graph-based programs, integrating with the Copilot SDK for tool execution.

## Public Interface

### Types

| Type | Description |
|------|-------------|
| `HadlRuntime` | The main runtime that executes graph-based programs |
| `RuntimeError` | Errors that can occur during execution (re-exported from types crate) |
| `StatefulError` | Wrapper that attaches state context to a RuntimeError |
| `StdinInput` | Simple stdin-based input provider |
| `Value` | Type-safe JSON value (re-exported from types crate) |

### Traits

| Trait | Description |
|-------|-------------|
| `InputProvider` | Async trait for providing user input |

### RuntimeError Variants

See `types::RuntimeError` for full documentation.

| Variant | Description |
|---------|-------------|
| `NoStartNode` | Graph has no entry point |
| `InvalidNode` | Invalid node index |
| `SchemaConversion(String)` | Schema conversion error |
| `SchemaValidation(ValidationError)` | JSON schema validation failed |
| `Input(String)` | Input error (e.g., no more inputs, channel closed) |
| `CopilotSdk(String)` | Copilot SDK error |
| `Json(serde_json::Error)` | JSON parsing error |

### StatefulError Methods

```rust
StatefulError::new(inner: RuntimeError, state: Option<usize>) -> StatefulError
error.state() -> Option<usize>  // Returns the state index where error occurred
error.inner() -> &RuntimeError  // Returns the underlying RuntimeError
```

### InputProvider Trait

```rust
#[async_trait]
pub trait InputProvider: Send + Sync {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError>;
}
```

### HadlRuntime Methods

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

## Example

```rust
use runtime::{HadlRuntime, StdinInput, InputProvider};
use graph::HadlGraph;

let graph = build_graph();
let mut runtime = HadlRuntime::new(graph);

// Subscribe to events
let mut events = runtime.subscribe();

// Run with stdin input
let input_provider = StdinInput;
let result = runtime.run(&input_provider, &client).await?;
```

## Custom Input Providers

Implement `InputProvider` for custom input sources:

```rust
struct MyInputProvider { /* ... */ }

#[async_trait]
impl InputProvider for MyInputProvider {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        // Custom input logic
    }
}
```
