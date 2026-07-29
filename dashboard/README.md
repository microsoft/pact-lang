# dashboard

Event-driven TUI dashboard for Pact runtime execution.

## Overview

This crate provides a terminal user interface for monitoring Pact program
execution. It displays a scrolling log of runtime events (workflow transitions,
tool calls, reasoning deltas, user prompts, etc.) and an interactive input area
for responding to prompts.

## Public Exports

```rust
pub struct DashboardState { ... }
pub struct LogEntry { ... }

pub fn render(state: &DashboardState, frame: &mut Frame);
pub async fn run_tui(
    event_rx: mpsc::UnboundedReceiver<RuntimeEvent>,
    input_tx: mpsc::UnboundedSender<String>,
) -> io::Result<()>;
```

## Types

| Type | Description |
|------|-------------|
| `DashboardState` | Internal state: log entries, input buffer, scroll position, prompt, completion/error status |
| `LogEntry` | A single log entry with a `category`, `message`, and ratatui `Style` |

## Functions

| Function | Description |
|----------|-------------|
| `render(state, frame)` | Render the dashboard layout (log panel + input panel) into a ratatui `Frame` |
| `run_tui(event_rx, input_tx)` | Async entry point — runs the full TUI event loop, consuming `RuntimeEvent`s and forwarding user input |

## DashboardState

```rust
pub struct DashboardState {
    pub log_entries: Vec<LogEntry>,
    pub prompt: Option<String>,
    pub input: String,
    pub error: Option<String>,
    pub finished: bool,
    pub scroll: u16,
}
```

### Methods

```rust
// Construction
DashboardState::new() -> DashboardState

// Event handling — dispatches a RuntimeEvent into the log
state.handle_event(RuntimeEvent)
```

## TUI Layout

```
┌───────────────────────────────────┐
│  Log                              │
│  (scrolling event log with        │
│   colored category prefixes)      │
│                                   │
├───────────────────────────────────┤
│  Input (prompt + user text)       │
└───────────────────────────────────┘
```

The layout is a two-row vertical split: the log panel fills all available
height, and the input panel is a fixed 3-line bar at the bottom.

## Features

- **Scrolling event log** — every `RuntimeEvent` variant is rendered as a
  styled line with a `[category]` prefix
- **Streaming reasoning display** — `ReasoningDelta` / `AssistantDelta` events
  appear in real time
- **Interactive input** — when a `UserPrompt` event arrives, the input bar
  shows the prompt and accepts text; Enter sends the response back via the
  `input_tx` channel
- **Keyboard controls** — Up/Down scroll the log, Backspace edits input,
  `q` (when finished) or Ctrl-C quits

## Log Entry Styles

| Category | Color | Modifier | Triggered by |
|----------|-------|----------|--------------|
| `system` | Green | — | `RuntimeEvent::Started` |
| `workflow` | Cyan | — | `RuntimeEvent::WorkflowEntered` |
| `eval` | DarkGray | — | `RuntimeEvent::ExprEvaluating` |
| `user` | Yellow | — | `RuntimeEvent::UserPrompt` |
| `input` | White | — | `RuntimeEvent::UserInput` |
| `tool` | Blue | — | `RuntimeEvent::ToolExecuting` |
| `tool` | Green | — | `RuntimeEvent::ToolComplete` |
| `think` | DarkGray | Italic | `RuntimeEvent::ReasoningDelta` |
| `reason` | DarkGray | — | `RuntimeEvent::Reasoning` |
| `assist` | White | — | `RuntimeEvent::AssistantDelta` |
| `done` | Green | Bold | `RuntimeEvent::Completed` |
| `error` | Red | Bold | `RuntimeEvent::Error` |

## Example

```rust
use dashboard::{DashboardState, render, run_tui};
use types::RuntimeEvent;
use tokio::sync::mpsc;

// Option A — use the full TUI event loop:
let (event_tx, event_rx) = mpsc::unbounded_channel();
let (input_tx, mut input_rx) = mpsc::unbounded_channel();

// Spawn the TUI on a dedicated task
tokio::spawn(async move {
    run_tui(event_rx, input_tx).await.unwrap();
});

// Feed events from the runtime
event_tx.send(RuntimeEvent::Started).unwrap();
event_tx.send(RuntimeEvent::WorkflowEntered("my_workflow".into())).unwrap();
event_tx.send(RuntimeEvent::UserPrompt("What's your name?".into())).unwrap();

// Read user input when the prompt is answered
let name = input_rx.recv().await.unwrap();

// Option B — render manually into an existing terminal:
let mut state = DashboardState::new();
state.handle_event(RuntimeEvent::Started);
state.handle_event(RuntimeEvent::WorkflowEntered("my_workflow".into()));

terminal.draw(|frame| {
    render(&state, frame);
})?;
```

## Testing

```bash
cargo test -p dashboard
```
