# runtime

Tree-walking AST interpreter for HADL programs.

## Overview

This crate provides the runtime that executes HADL programs by recursively evaluating the parsed AST. It integrates with the Copilot SDK for tool and agent execution, supports Cedar policy enforcement, and emits structured events for dashboard/TUI consumption.

## Public Exports

```rust
pub use types::RuntimeError;
pub use copilot::CopilotClient;

pub struct Interpreter<I: InputProvider> { ... }
pub struct InterpreterContext<I: InputProvider> { ... }
pub struct StdinInput;
pub trait InputProvider { ... }
pub enum InterpreterError { ... }
```

## Types

| Type | Description |
|------|-------------|
| `Interpreter<I>` | Tree-walking AST interpreter with variable environment and call counter |
| `InterpreterContext<I>` | Runtime context: input provider, Copilot client, policy validator, event channel |
| `InterpreterError` | Errors during interpretation |
| `CopilotClient` | Wrapper around the Copilot SDK for tool/agent calls (see `copilot.rs`) |
| `StdinInput` | Simple stdin-based input provider |
| `RuntimeError` | Low-level runtime errors (re-exported from `types`) |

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

## InterpreterContext

Holds all external dependencies injected into the interpreter:

```rust
pub struct InterpreterContext<I: InputProvider> {
    pub input_provider: Arc<I>,                                  // User input source
    pub copilot_client: Option<Arc<CopilotClient>>,              // Copilot SDK (tool/agent calls)
    pub policy_validator: Option<Arc<CedarValidator>>,            // Cedar policy enforcement
    pub event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,   // Event stream for TUI/dashboard
}
```

## Interpreter Methods

```rust
// Construction
Interpreter::new(ctx: InterpreterContext<I>) -> Self

// Execution — finds the first workflow declaration and evaluates its body
async fn run(&mut self, program: &Program) -> Result<JsonValue, InterpreterError>

// Recursive evaluator — dispatches on each Expr variant
fn eval(&mut self, expr: &Expr) -> Pin<Box<dyn Future<Output = Result<JsonValue, InterpreterError>> + '_>>
```

## InterpreterError

```rust
pub enum InterpreterError {
    NoWorkflow,                // No workflow declaration found in program
    UndefinedVariable(String), // Referenced a variable not in scope
    AssignToImmutable(String), // Attempted mutation of a `let` binding
    TypeMismatch(String),      // Unexpected value type at runtime
    FieldNotFound(String),     // Record field access on missing key
    IndexOutOfBounds(usize),   // Array index out of range
    NotImplemented(String),    // Feature not yet supported
    PolicyViolation(String),   // Cedar policy denied the operation
    CopilotError(String),      // Copilot SDK returned an error
    JsError(String),           // JavaScript evaluation error (boa_engine)
    Runtime(RuntimeError),     // Underlying runtime error (I/O, etc.)
}
```

## RuntimeEvent

Events emitted through the `event_tx` channel in `InterpreterContext`:

| Event | Description |
|-------|-------------|
| `Started` | Interpreter started execution |
| `WorkflowEntered(String)` | Entered a named workflow |
| `ExprEvaluating(String)` | Evaluating an expression (short description) |
| `UserPrompt(String)` | Waiting for user input with the given prompt |
| `UserInput(Value)` | User provided input |
| `ToolExecuting(String)` | Tool/agent execution started |
| `ToolComplete(Value)` | Tool/agent execution completed |
| `ReasoningDelta(String)` | Streaming reasoning delta from Copilot |
| `Reasoning(String)` | Complete reasoning block from Copilot |
| `AssistantDelta(String)` | Streaming assistant message delta |
| `Completed(Value)` | Execution completed successfully |
| `Error(String)` | Error occurred during execution |

## CopilotClient

Wrapper around the Copilot SDK that manages two sessions — one for tool calls (strict JSON system prompt) and one for agent calls (flexible prompt). Supports headless and streaming modes.

```rust
// Initialize with optional event channel and streaming mode
CopilotClient::init(event_tx: Option<...>) -> Result<Self, CopilotError>
CopilotClient::init_with_streaming(event_tx: Option<...>, streaming: bool) -> Result<Self, CopilotError>

// Execute calls
async fn tool_call(&self, description: &str) -> Result<JsonValue, CopilotError>
async fn agent_call(&self, instruction: &str) -> Result<JsonValue, CopilotError>

// Shutdown
async fn shutdown(self)
```

## Example

```rust
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    // Parse a .hadl source file with the pest parser
    let source = std::fs::read_to_string("hello.hadl").unwrap();
    let program = syntax::parse_program(&source).unwrap();

    let ctx = InterpreterContext {
        input_provider: Arc::new(StdinInput),
        copilot_client: None,
        policy_validator: None,
        event_tx: None,
    };

    let result = Interpreter::new(ctx).run(&program).await.unwrap();
    println!("{result}");
}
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

1. `run()` finds the first `workflow` declaration in the program
2. For each expression, `eval()` recursively interprets:
   - **Literals & variables**: resolve from the environment (`HashMap<String, (JsonValue, bool)>`)
   - **`let` / `var` bindings**: evaluate the value and insert into the environment
   - **`user` prompts**: call `InputProvider::prompt()`, emit `UserPrompt` / `UserInput` events
   - **`tool` prompts**: call `CopilotClient::tool_call()`, emit `ToolExecuting` / `ToolComplete` events
   - **`agent` prompts**: call `CopilotClient::agent_call()`, emit `ToolExecuting` / `ToolComplete` events
   - **Before tool/agent calls**: `check_policy()` validates against Cedar policies (if configured)
   - **Control flow**: `if`/`while`/`for` evaluated as expected
   - **Data structures**: arrays, records, field access, indexing, record updates
   - **Comparisons**: `==`, `!=`, `<`, `<=`, `>`, `>=`
   - **`js` expressions**: call `eval_js()` with boa_engine, inject HADL variables into JS scope, convert result back
3. All values are `serde_json::Value` at runtime
4. String interpolation replaces `{var}` in prompts with environment values
5. Returns the final value from the workflow body

## Testing

```bash
cargo test -p runtime
```
