# HADL - Copilot Instructions

## Build & Test Commands

```bash
# Build entire workspace
cargo build

# Run all tests
cargo test

# Run tests for a specific crate
cargo test -p types
cargo test -p graph
cargo test -p runtime
cargo test -p plugin

# Run a single test by name
cargo test test_example_graph

# Install CLI locally
cargo install --path cli

# Run with TUI dashboard
hadl tui examples/schema.json

# Run headless
hadl run examples/schema.json
```

## Architecture

HADL is a runtime for executing agentic programs as directed graphs, built on the Copilot SDK.

### Workspace Crates (dependency order)

1. **`types`** - Core types: `SchemaType`, `Value`, `State`, `Edge`, `RuntimeEvent`, errors
2. **`graph`** - `HadlGraph` using petgraph; JSON serialization for graph files
3. **`plugin`** - `StateTrait` interface and `PluginManager` for extensible execution
4. **`plugin-js`** - JavaScript plugin via Boa engine
5. **`plugin-bash`** - Shell command plugin via tokio::process
6. **`runtime`** - `HadlRuntime` executes graphs with `InputProvider` trait for user I/O
7. **`dashboard`** - TUI visualization with ratatui
8. **`cli`** - `hadl` binary combining runtime + dashboard

### Data Flow

```
Graph JSON → HadlGraph → HadlRuntime.run() → traverses nodes:
  - User state  → InputProvider.prompt() → validate → Ok/Err edge
  - Tool state  → Copilot SDK session → tool call → Ok edge
  - Plugin state → PluginManager.execute() → Ok/Err edge
```

### Key Types

- **`State`** enum: `User { prompt, inputs, output }`, `Tool { description, inputs, output }`, `Plugin { plugin_type, command, inputs, output }`
- **`Edge`** struct with `kind: EdgeKind` (Ok/Err) and `binding: String` for data flow
- **`SchemaType`** - JSON Schema ADT with subtyping via `PartialOrd`
- **`Value`** - newtype over `serde_json::Value` with schema validation

### Graph JSON Format

```json
{
  "starting_state": 0,
  "states": [
    { "id": 0, "type": "user", "prompt": "...", "output": {...} },
    { "id": 1, "type": "tool", "description": "...", "inputs": [...], "output": {...} },
    { "id": 2, "type": "plugin", "plugin_type": "javascript", "command": "...", "output": {...} }
  ],
  "edges": [
    { "from": 0, "to": 1, "edge": "ok", "binding": "input_name" }
  ]
}
```

## Key Conventions

### State inputs/outputs

- Entry nodes (no incoming edges) have empty `inputs`
- Non-entry nodes declare `inputs: Vec<Arg>` specifying expected bindings
- Edge `binding` field maps the source node's output to a named input on the target

### Plugin Implementation

Plugins implement `StateTrait`:

```rust
#[async_trait]
impl StateTrait for MyPlugin {
    fn plugin_type(&self) -> &'static str { "my_type" }
    async fn eval(&self, command: &str, input: &Value, schema: &SchemaType, events: PluginEventSender)
        -> Result<Value, RuntimeError>;
}
```

Register via `PluginManager::register(Arc::new(MyPlugin))`.

### Error Handling

- Use `types::RuntimeError` variants for runtime failures
- `StatefulError` wraps `RuntimeError` with node context
- Validation errors use `types::ValidationError`
- All errors derive `thiserror::Error`

### Async Runtime

- Tokio async throughout; `#[tokio::main]` in CLI
- `InputProvider` trait is async for TUI integration
- Plugins receive `PluginEventSender` channel for streaming stdout/stderr

### TUI Dashboard

The dashboard uses adaptive layout based on graph size:

- **Graph widget** expands to fit content, up to a maximum
- **Train of Thought** shrinks to minimum 40 chars when graph needs space
- **Scrolling** enabled when graph exceeds available space (↔ ↕ indicators in title)

Keyboard controls:
- Arrow keys: scroll graph (when not in input mode)
- `q` or `Esc`: quit
- `Ctrl+C`: force quit
- Type + Enter: submit input when prompted

Key state in `DashboardState`:
- `graph_scroll_x/y`: viewport scroll offsets
- `cached_graph_size`: computed once from `render_to_grid().size()`

### Testing

- Unit tests in each crate under `#[cfg(test)]`
- Integration tests in `runtime/tests/` and `types/tests/`
- Use `MockInput` struct (in runtime tests) for testing user interactions
