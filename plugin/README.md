# plugin

Plugin system for HADL runtime.

## Overview

This crate provides the infrastructure for dynamically adding custom state types to HADL graphs via plugins. Plugins implement the `StateTrait` and are registered with a `PluginManager`.

## Public Exports

```rust
pub trait StateTrait: Send + Sync { ... }
pub struct PluginManager { ... }
pub type PluginEventSender = mpsc::UnboundedSender<RuntimeEvent>;
```

## StateTrait

Plugins implement this async trait to provide custom execution logic:

```rust
#[async_trait]
pub trait StateTrait: Send + Sync {
    /// Unique identifier (e.g., "javascript", "bash")
    fn plugin_type(&self) -> &'static str;
    
    /// Execute command with input, validate output against schema.
    /// Emit stdout/stderr events via the channel for real-time streaming.
    async fn eval(
        &self,
        command: &str,
        input: &Value,
        schema: &SchemaType,
        events: PluginEventSender,
    ) -> Result<Value, RuntimeError>;
}
```

## Streaming Events

Plugins can emit events during execution for real-time output:

```rust
// In your plugin's eval method:
let _ = events.send(RuntimeEvent::PluginStdout(
    self.plugin_type().to_string(),
    "output line".to_string(),
));

let _ = events.send(RuntimeEvent::PluginStderr(
    self.plugin_type().to_string(),
    "error message".to_string(),
));
```

These events are forwarded to the TUI dashboard for real-time display.

## PluginManager

Manages plugin registration and execution:

```rust
let mut manager = PluginManager::new();

// Register plugins
manager.register(Arc::new(MyPlugin::new()));

// Query
manager.get("my_plugin") -> Option<Arc<dyn StateTrait>>
manager.list_plugins() -> Vec<&str>
manager.len() -> usize
manager.is_empty() -> bool

// Execute (requires event channel)
let (tx, rx) = mpsc::unbounded_channel();
manager.execute("my_plugin", "code", &input, &schema, tx).await?
```

## Creating a Plugin

```rust
use async_trait::async_trait;
use plugin::{PluginEventSender, StateTrait};
use types::{RuntimeError, RuntimeEvent, SchemaType, Value};

pub struct MyPlugin;

#[async_trait]
impl StateTrait for MyPlugin {
    fn plugin_type(&self) -> &'static str {
        "my_plugin"
    }

    async fn eval(
        &self,
        command: &str,
        input: &Value,
        schema: &SchemaType,
        events: PluginEventSender,
    ) -> Result<Value, RuntimeError> {
        // Emit progress
        let _ = events.send(RuntimeEvent::PluginStdout(
            "my_plugin".to_string(),
            "Starting...".to_string(),
        ));
        
        // Execute command
        let result = execute_my_logic(command, input)?;
        
        // Validate against schema
        result.validate(schema)?;
        
        Ok(result)
    }
}
```

## Graph Usage

Plugin states in graphs:

```json
{
  "states": [
    {
      "id": 0,
      "type": "plugin",
      "plugin_type": "javascript",
      "command": "input.name.toUpperCase()",
      "schema": { "type": "string" }
    }
  ]
}
```

## Built-in Plugins

| Plugin | Crate | Description |
|--------|-------|-------------|
| `javascript` | `plugin-js` | Execute JavaScript via Boa engine, captures `console.log`/`console.error` |
| `bash` | `plugin-bash` | Execute shell commands with streaming output |

## Error Handling

- `RuntimeError::PluginNotFound(plugin_type)` - No plugin registered for type
- `RuntimeError::Plugin(plugin_type, message)` - Plugin execution failed

## Testing

```bash
cargo test -p plugin
```
