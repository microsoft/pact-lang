# dashboard

TUI dashboard for visualizing HADL execution.

## Overview

This crate provides a terminal user interface for visualizing HADL graph execution, displaying the graph structure, train-of-thought reasoning, and interactive prompts.

## Public Interface

### Types

| Type | Description |
|------|-------------|
| `HadlDashboard` | Main dashboard component for TUI rendering |
| `DashboardState` | Internal state for the dashboard |
| `LogEntry` | A styled log entry with type and content |
| `LogEntryType` | Enum for styling log entries (System, Node, Thought, Tool, Result, User, Error, Completed) |

### Functions

| Function | Description |
|----------|-------------|
| `init_terminal()` | Initialize the terminal for TUI mode |
| `restore_terminal()` | Restore the terminal to normal mode |

### HadlDashboard Methods

```rust
// Construction
HadlDashboard::new() -> HadlDashboard

// Event handling
dashboard.handle_event(RuntimeEvent)

// Rendering
dashboard.draw(&mut Frame, &HadlGraph)

// Input management
dashboard.get_input() -> &str
dashboard.push_char(char)
dashboard.pop_char()
dashboard.clear_input()
dashboard.take_input() -> String

// State queries
dashboard.needs_input() -> bool
dashboard.is_completed() -> bool
```

## TUI Layout

```
┌─────────────────┬─────────────────┐
│  Graph          │ Train-of-Thought│
│  (force-directed│ (scrolling log) │
│  layout, cyclic │                 │
│  supported)     │                 │
├─────────────────┴─────────────────┤
│  Interactive Prompt (full width)  │
└───────────────────────────────────┘
```

## Features

- **Graph visualization** using ascii-petgraph with force-directed layout
- **Current node highlighting** with color API
- **Streaming reasoning display** with auto-scroll
- **Interactive input** with cursor support

## Example

```rust
use dashboard::{HadlDashboard, init_terminal, restore_terminal};
use types::RuntimeEvent;
use graph::HadlGraph;

let mut terminal = init_terminal()?;
let mut dashboard = HadlDashboard::new();

// Handle events from runtime
dashboard.handle_event(RuntimeEvent::Reasoning { text: "Thinking...".into() });

// Render
terminal.draw(|frame| {
    dashboard.draw(frame, &graph);
})?;

restore_terminal()?;
```
