# HADL Examples

Example workflow graphs demonstrating HADL capabilities.

## Running Examples

```bash
# With TUI dashboard
hadl tui examples/schema.json

# Headless mode
hadl run examples/schema.json

# With plugins disabled
hadl run examples/schema.json --no-plugins
```

## Examples

| File | Description |
|------|-------------|
| `schema.json` | Interactive JSON schema builder with user feedback loop |
| `architect.json` | Meta-workflow that generates HADL graphs from descriptions |
| `parallel.json` | Fan-out/fan-in pattern with parallel plugin execution |
| `plugin-demo.json` | JavaScript plugin with object transformation |

## Graph JSON Format

```json
{
  "starting_state": 0,
  "states": [...],
  "edges": [...]
}
```

### State Types

**User** - Prompts for input:
```json
{
  "id": 0,
  "type": "user",
  "prompt": "Enter your name:",
  "inputs": [
    { "name": "context", "schema": { "type": "object" } }
  ],
  "output": { "type": "string" }
}
```

**Tool** - Invokes Copilot SDK:
```json
{
  "id": 1,
  "type": "tool",
  "description": "Generate a greeting message",
  "inputs": [
    { "name": "name", "schema": { "type": "string" } }
  ],
  "output": { "type": "string" }
}
```

**Plugin** - Executes JavaScript or Bash:
```json
{
  "id": 2,
  "type": "plugin",
  "plugin_type": "javascript",
  "command": "name.toUpperCase()",
  "inputs": [
    { "name": "name", "schema": { "type": "string" } }
  ],
  "output": { "type": "string" }
}
```

### Fields

| Field | Required | Description |
|-------|----------|-------------|
| `id` | Yes | Unique integer identifier |
| `type` | Yes | `user`, `tool`, or `plugin` |
| `prompt` | User only | Message shown to user |
| `description` | Tool only | Task description for Copilot |
| `plugin_type` | Plugin only | `javascript` or `bash` |
| `command` | Plugin only | Code to execute |
| `inputs` | No | Array of `{name, schema}` for expected inputs (omit for entry nodes) |
| `output` | Yes | Schema to validate node output |

### Edges

```json
{
  "from": 0,
  "to": 1,
  "edge": "ok",
  "binding": "user_input"
}
```

| Field | Description |
|-------|-------------|
| `from` | Source node ID |
| `to` | Target node ID |
| `edge` | `ok` for success path, `err` for error/rejection path |
| `binding` | Name to bind source output to in target's `inputs` |

### Data Flow

1. Entry nodes (no incoming edges) have empty or omitted `inputs`
2. Edge `binding` maps source output → target input by name
3. Target node receives inputs as `{binding_name: value}` map
4. Fan-in: multiple edges can feed different bindings to same node
