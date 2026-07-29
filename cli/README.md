# cli

Command-line interface for running Pact programs.

## Overview

This crate provides the `pact` binary for running Pact programs in headless or interactive TUI mode. It reads `.pact` source files, parses them via the pest PEG grammar, type-checks the AST, and executes them through the tree-walking interpreter.

## Installation

```bash
cargo install --path cli
```

## Usage

```
pact <PROGRAM> [OPTIONS]
```

**Arguments:**
- `<PROGRAM>` — Path to a Pact source file (`.pact`)

**Options:**
- `--tui` — Run with interactive TUI dashboard
- `--policy <FILE>` — Path to a Cedar policy file (JSON) for runtime permission enforcement
- `--copilot` — Connect to GitHub Copilot SDK for real tool/agent calls

### Headless mode (default)

Runs the program with stdin for user prompts and prints the final result as JSON to stdout.

```bash
pact program.pact
```

### TUI mode

Launches the full interactive TUI dashboard with:
- Graph visualization (force-directed ASCII layout)
- Train-of-thought display (streaming reasoning)
- Interactive input prompts

```bash
pact program.pact --tui
```

**Keyboard controls (TUI):**
- Type to enter input when prompted
- `Enter` to submit input
- `Backspace` to delete
- `q` to quit (when not in input mode)
- `Ctrl+C` or `Esc` to exit

### Copilot SDK

Pass `--copilot` to connect to the GitHub Copilot SDK for real tool and agent calls. In TUI mode, streaming reasoning events are forwarded to the dashboard.

```bash
pact program.pact --copilot
pact program.pact --tui --copilot
```

### Cedar policy enforcement

Pass `--policy` with a Cedar policy JSON file to enforce runtime permissions on node actions.

```bash
pact program.pact --policy permissions-policy.json
```

Programs can also embed policy paths directly using the `@policy` pragma:

```pact
@policy "permissions-policy.json"

workflow demo() -> String {
    let result: String = tool "Query data" as "db_admin"
    result
}
```

The `@policy` path is resolved relative to the `.pact` file's directory. The `--policy` CLI flag takes precedence over the pragma if both are specified.

### Combined flags

All flags can be combined freely:

```bash
pact program.pact --tui --copilot --policy permissions-policy.json
```

## How it works

1. The Pact source file is read as a string.
2. `syntax::parse_program()` parses it into an AST (pest parser).
2b. `typecheck::check_program()` validates the AST.
3. If `--policy` is provided or the program contains an `@policy` pragma, the Cedar policy JSON is loaded and a `CedarValidator` is created. The `--policy` flag takes precedence over the pragma. Pragma paths are resolved relative to the `.pact` file's directory.
4. An `InterpreterContext` is assembled with:
   - An input provider (`StdinInput` in headless mode, `TuiInput` in TUI mode)
   - An optional `CopilotClient` (when `--copilot` is set)
   - An optional `PolicyValidator` (when `--policy` is set or `@policy` pragma is present)
   - An optional event channel (when `--tui` is set, for streaming events to the dashboard)
5. The `Interpreter` runs the program asynchronously.
6. In headless mode the result is printed as pretty-printed JSON. In TUI mode the dashboard displays events in real time.

## Testing

```bash
cargo test -p cli
```
