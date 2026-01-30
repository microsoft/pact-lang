# plugin-bash

Shell/Bash plugin for HADL with streaming output.

## Overview

This crate provides a plugin that executes shell commands with real-time output streaming to the TUI dashboard. On Unix systems, it uses a pseudo-terminal (PTY) for proper terminal emulation. On Windows, it uses `tokio::process`.

## Installation

Add to your `Cargo.toml`:

```toml
[dependencies]
plugin-bash = { path = "../plugin-bash" }
```

## Usage

### Register with PluginManager

```rust
use plugin::PluginManager;
use plugin_bash::BashPlugin;
use std::sync::Arc;

let mut manager = PluginManager::new();
manager.register(Arc::new(BashPlugin::default()));
```

### Graph Definition

```json
{
  "states": [
    {
      "id": 0,
      "type": "plugin",
      "plugin_type": "bash",
      "command": "echo 'hello world'",
      "schema": { "type": "string" }
    }
  ]
}
```

## Shell Configuration

### Default Shell

- **Windows**: `cmd /C`
- **Unix/Linux/macOS**: `/bin/bash -c`

### Custom Shells

```rust
// PowerShell
let plugin = BashPlugin::powershell();

// Cygwin bash on Windows
let plugin = BashPlugin::cygwin();

// Custom shell
let plugin = BashPlugin::new("/bin/zsh", "-c");
```

## Streaming Output

Output is streamed to the dashboard in real-time:

- **stdout** → `RuntimeEvent::PluginStdout`
- **stderr** → `RuntimeEvent::PluginStderr` (Windows only, separate from stdout)

On Unix with PTY, stdout and stderr are merged (typical terminal behavior).

## Environment

The input value is available via:

- **`HADL_INPUT`** - Environment variable containing JSON-serialized input

### Examples

```bash
# Unix: Access input
echo $HADL_INPUT

# Windows cmd: Access input
echo %HADL_INPUT%

# PowerShell: Access input
Write-Output $env:HADL_INPUT

# Output JSON
echo '{"status": "success", "count": 42}'

# Use jq for processing (if installed)
echo $HADL_INPUT | jq '.name'
```

## Output Handling

1. Command stdout is captured (while streaming to dashboard)
2. Whitespace is trimmed
3. Parsed as JSON if valid, otherwise treated as string
4. Validated against schema

| stdout | Parsed Result |
|--------|---------------|
| `{"key": "value"}` | `object` |
| `[1, 2, 3]` | `array` |
| `42` | `integer` |
| `hello world` | `string` (fallback) |
| (empty) | `null` |

## Error Handling

Errors are wrapped in `RuntimeError::Plugin("bash", message)`:

- **Non-zero exit code** - Command failed
- **Execution error** - Command couldn't be started
- **Schema validation** - Output doesn't match expected schema

## Platform Differences

| Feature | Unix | Windows |
|---------|------|---------|
| Terminal | PTY (`portable-pty`) | `tokio::process` |
| Streaming | Real-time chunks | After completion |
| stderr | Merged with stdout | Separate |

## Security Considerations

⚠️ **Warning**: This plugin executes arbitrary shell commands. Consider:

- Only use with trusted graph definitions
- Avoid user-provided commands in production
- Consider sandboxing or containerization

## Testing

```bash
cargo test -p plugin-bash
```

## Dependencies

- `tokio` - Async process execution
- `portable-pty` - PTY for Unix (optional on Windows)
- `plugin` - Plugin trait and manager
- `types` - HADL types (Value, SchemaType, RuntimeError)
