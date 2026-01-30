# cli

Command-line interface for running HADL programs.

## Overview

This crate provides the `hadl` binary with subcommands for running HADL graphs in TUI or headless mode.

## Installation

```bash
cargo install --path cli
```

## Usage

```
hadl <COMMAND>

Commands:
  tui   Run with interactive TUI dashboard
  run   Run without TUI (headless mode)
  help  Print this message or the help of the given subcommand(s)
```

### `hadl tui`

Launches the full interactive TUI dashboard with:
- Graph visualization (force-directed ASCII layout)
- Train-of-thought display (streaming reasoning)
- Interactive input prompts

```bash
# Run with the example graph
hadl tui examples/schema.json

# With JSON logging
hadl tui examples/schema.json -l session.json
```

**Arguments:**
- `<GRAPH>` — Graph file (JSON)

**Options:**
- `-l, --log <FILE>` — JSON log file for session recording

**Keyboard:**
- Type to enter input when prompted
- `Enter` to submit input
- `Backspace` to delete
- `q` to quit (when not in input mode)
- `Ctrl+C` or `Esc` to exit

### `hadl run`

Runs the graph in headless mode (no TUI).

```bash
# Interactive stdin prompts
hadl run examples/schema.json

# With transcript file (automated input)
hadl run examples/schema.json -i transcript.txt

# With JSON logging
hadl run examples/schema.json -l session.json

# Combined: transcript input with logging
hadl run examples/schema.json -i transcript.txt -l session.json
```

**Arguments:**
- `<GRAPH>` — Graph file (JSON)

**Options:**
- `-i, --input <FILE>` — Transcript file with newline-separated user inputs
- `-l, --log <FILE>` — JSON log file for session recording

## Transcript Format

A transcript file contains one input per line, consumed in order:

```
my first input
yes
some other response
```

## Log File Format

The log file is a JSON array of entries with state tracking:

```json
[
  { "id": 0, "type": "user", "msg": "my first input" },
  { "id": 1, "type": "thought", "msg": "Let me think about this..." },
  { "id": 1, "type": "agent", "msg": "Here's my response" },
  { "id": null, "type": "error", "msg": "Something went wrong" }
]
```

**Fields:**
- `id` — State number that produced this message (null for errors without state context)
- `type` — Entry type
- `msg` — Message content

**Entry types:**
- `user` — User's response/input
- `thought` — Train-of-thought reasoning from Copilot SDK
- `agent` — Agent response or tool output
- `error` — Error message

## Input Providers

The CLI implements these input providers:

| Provider | Used By | Description |
|----------|---------|-------------|
| `TuiInputProvider` | `hadl tui` | Channel-based input from TUI |
| `StdinInput` | `hadl run` | Simple stdin prompts |
| `TranscriptInputProvider` | `hadl run -i` | Reads from file |

## Example Session

```bash
# Run with TUI and log the session
$ hadl tui examples/schema.json -l session.json

# Run headless with manual input
$ hadl run examples/schema.json
[Started]
[Node 0]
What data schema are we building today?
> A user profile with name and email
[Node 1]
[Tool] Create a schema for the user's data structure
[Thought] ...
[Result] {"type": "object", ...}

# Run with pre-recorded inputs and logging
$ echo -e "user profile\nyes" > inputs.txt
$ hadl run examples/schema.json -i inputs.txt -l session.json
```

## Testing

```bash
cargo test -p cli
```
