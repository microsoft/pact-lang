# plugin-js

JavaScript plugin for HADL using the Boa engine.

## Overview

This crate provides a plugin that executes JavaScript code using the [Boa JavaScript engine](https://github.com/boa-dev/boa). Console output (`console.log`, `console.error`, etc.) is captured and streamed to the TUI dashboard in real-time.

## Installation

Add to your `Cargo.toml`:

```toml
[dependencies]
plugin-js = { path = "../plugin-js" }
```

## Usage

### Register with PluginManager

```rust
use plugin::PluginManager;
use plugin_js::JsPlugin;
use std::sync::Arc;

let mut manager = PluginManager::new();
manager.register(Arc::new(JsPlugin::new()));
```

### Graph Definition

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

## JavaScript Environment

- **`input`** - Global variable containing the input value from the previous state
- **`console.log(...)`** - Streamed to dashboard as `PluginStdout`
- **`console.error(...)`** - Streamed to dashboard as `PluginStderr`
- **`console.warn(...)`** - Streamed to dashboard as `PluginStderr` with `[warn]` prefix
- **`console.info(...)`** - Streamed to dashboard as `PluginStdout` with `[info]` prefix
- Return value is the last expression evaluated

### Examples

```javascript
// Simple expression
1 + 2  // Returns 3

// Access input
input.name.toUpperCase()  // Returns "ALICE" if input is {"name": "alice"}

// Return object
({result: input.value * 2, processed: true})

// Array operations
input.items.map(x => x * 2)

// Console output (streamed to TUI)
console.log("Processing:", input.name);
console.error("This is an error");
42  // Final return value
```

## Supported Types

| JavaScript Type | JSON Type |
|-----------------|-----------|
| `null` / `undefined` | `null` |
| `boolean` | `boolean` |
| `number` (integer) | `integer` |
| `number` (float) | `number` |
| `string` | `string` |
| `Array` | `array` |
| `Object` | `object` |

## Error Handling

Errors are wrapped in `RuntimeError::Plugin("javascript", message)`:

- **Syntax errors** - Invalid JavaScript code
- **Runtime errors** - Exceptions thrown during execution
- **Schema validation** - Result doesn't match expected schema

## Testing

```bash
cargo test -p plugin-js
```

## Dependencies

- `boa_engine` - JavaScript engine (ECMAScript 2020)
- `boa_runtime` - Console and runtime APIs
- `boa_gc` - Garbage collection traits
- `plugin` - Plugin trait and manager
- `types` - HADL types (Value, SchemaType, RuntimeError)
