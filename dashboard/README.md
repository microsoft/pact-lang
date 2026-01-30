# dashboard

TUI dashboard for visualizing HADL execution.

## Overview

This crate provides a terminal user interface for visualizing HADL graph execution, displaying the graph structure, train-of-thought reasoning, and interactive prompts.

## Public Exports

```rust
pub struct HadlDashboard { ... }
pub struct DashboardState { ... }
pub struct LogEntry { ... }
pub enum LogEntryType { ... }

pub fn init_terminal() -> io::Result<Terminal<...>>;
pub fn restore_terminal() -> io::Result<()>;
```

## Types

| Type | Description |
|------|-------------|
| `HadlDashboard` | Main dashboard component for TUI rendering |
| `DashboardState` | Internal state (current node, log entries, input buffer) |
| `LogEntry` | A styled log entry with type and content |
| `LogEntryType` | Enum for styling (System, Node, Thought, Tool, Result, User, Error, Completed) |

## Functions

| Function | Description |
|----------|-------------|
| `init_terminal()` | Initialize terminal for TUI mode (raw mode, alternate screen) |
| `restore_terminal()` | Restore terminal to normal mode |

## HadlDashboard Methods

```rust
// Construction
HadlDashboard::new() -> HadlDashboard
HadlDashboard::default() -> HadlDashboard

// Event handling
dashboard.handle_event(RuntimeEvent)

// Rendering
dashboard.draw(&mut Frame, &HadlGraph)

// Input management
dashboard.get_input() -> &str
dashboard.cursor_pos() -> usize
dashboard.push_char(char)
dashboard.pop_char()
dashboard.delete_char()
dashboard.clear_input()
dashboard.take_input() -> String

// Cursor movement
dashboard.move_cursor_left()
dashboard.move_cursor_right()
dashboard.move_cursor_home()
dashboard.move_cursor_end()

// History navigation
dashboard.history_up()
dashboard.history_down()

// State queries
dashboard.needs_input() -> bool
dashboard.is_completed() -> bool
dashboard.state() -> &DashboardState
```

## DashboardState Fields

```rust
pub struct DashboardState {
    pub current_node: Option<NodeIndex>,
    pub log_entries: Vec<LogEntry>,
    pub current_reasoning: String,
    pub prompt: Option<String>,
    pub input: String,
    pub cursor_pos: usize,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub history_draft: String,
    pub scroll_offset: u16,
    pub completed: bool,
    pub error: Option<String>,
}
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
- **Current node highlighting** with color (yellow border/text)
- **Streaming reasoning display** with auto-scroll
- **Interactive input** with cursor support

## LogEntryType Colors

| Type | Color | Prefix |
|------|-------|--------|
| System | DarkGray | (none) |
| Node | Cyan | `[Node]` |
| Thought | DarkGray | `[Thought]` |
| Tool | Blue | `[Tool]` |
| Result | Green | `[Result]` |
| User | Yellow | `[User]` |
| Error | Red | `[Error]` |
| Completed | Green | `[Done]` |

## Example

```rust
use dashboard::{HadlDashboard, init_terminal, restore_terminal};
use types::RuntimeEvent;
use graph::HadlGraph;

let mut terminal = init_terminal()?;
let mut dashboard = HadlDashboard::new();

// Handle events from runtime
dashboard.handle_event(RuntimeEvent::Started);
dashboard.handle_event(RuntimeEvent::NodeEntered(node_index));
dashboard.handle_event(RuntimeEvent::UserPrompt("What's your name?".into()));

// Render
terminal.draw(|frame| {
    dashboard.draw(frame, &graph);
})?;

// Handle input
if dashboard.needs_input() {
    dashboard.push_char('A');
    let input = dashboard.take_input();
}

restore_terminal()?;
```

## Testing

```bash
cargo test -p dashboard
```
