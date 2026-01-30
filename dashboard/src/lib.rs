//! TUI dashboard for visualizing HADL execution.

use ascii_petgraph::AsciiGraphExt;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::ExecutableCommand;
use graph::{HadlGraph, State};
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame, Terminal,
};
use std::collections::HashMap;
use std::io::{self, stdout};
use types::RuntimeEvent;

/// Type of log entry for styling purposes.
#[derive(Debug, Clone)]
pub enum LogEntryType {
    System,
    Node,
    Thought,
    Tool,
    Result,
    User,
    Error,
    Completed,
    PluginOutput,
    PluginError,
}

/// A styled log entry.
#[derive(Debug, Clone)]
pub struct LogEntry {
    pub entry_type: LogEntryType,
    pub content: String,
}

impl LogEntry {
    pub fn new(entry_type: LogEntryType, content: String) -> Self {
        Self { entry_type, content }
    }

    pub fn color(&self) -> Color {
        match self.entry_type {
            LogEntryType::System => Color::DarkGray,
            LogEntryType::Node => Color::Cyan,
            LogEntryType::Thought => Color::DarkGray,
            LogEntryType::Tool => Color::Blue,
            LogEntryType::Result => Color::Green,
            LogEntryType::User => Color::Yellow,
            LogEntryType::Error => Color::Red,
            LogEntryType::Completed => Color::Green,
            LogEntryType::PluginOutput => Color::White,
            LogEntryType::PluginError => Color::LightRed,
        }
    }

    pub fn prefix(&self) -> &'static str {
        match self.entry_type {
            LogEntryType::System => "",
            LogEntryType::Node => "[Node] ",
            LogEntryType::Thought => "[Thought] ",
            LogEntryType::Tool => "[Tool] ",
            LogEntryType::Result => "[Result] ",
            LogEntryType::User => "[User] ",
            LogEntryType::Error => "[Error] ",
            LogEntryType::Completed => "[Done] ",
            LogEntryType::PluginOutput => "[>] ",
            LogEntryType::PluginError => "[!] ",
        }
    }
}

/// Minimum width for the Train of Thought widget.
const MIN_TOT_WIDTH: u16 = 40;

/// Default graph width percentage when graph fits comfortably.
const DEFAULT_GRAPH_PERCENT: u16 = 40;

/// Dashboard state for rendering.
#[derive(Default)]
pub struct DashboardState {
    /// Current node being executed.
    pub current_node: Option<NodeIndex>,
    /// Train-of-thought log entries.
    pub log_entries: Vec<LogEntry>,
    /// Current reasoning line being streamed.
    pub current_reasoning: String,
    /// User prompt to display.
    pub prompt: Option<String>,
    /// User input buffer.
    pub input: String,
    /// Cursor position within the input buffer.
    pub cursor_pos: usize,
    /// Input history for up/down navigation.
    pub history: Vec<String>,
    /// Current position in history (None = not browsing history).
    pub history_index: Option<usize>,
    /// Temporary storage for current input when browsing history.
    pub history_draft: String,
    /// Scroll offset for reasoning log.
    pub scroll_offset: u16,
    /// Whether the runtime has completed.
    pub completed: bool,
    /// Last error message.
    pub error: Option<String>,
    /// Horizontal scroll offset for graph widget.
    pub graph_scroll_x: u16,
    /// Vertical scroll offset for graph widget.
    pub graph_scroll_y: u16,
    /// Cached graph dimensions (width, height) after rendering.
    pub cached_graph_size: Option<(usize, usize)>,
}

/// The HADL dashboard provides a terminal UI for graph visualization and interaction.
pub struct HadlDashboard {
    state: DashboardState,
}

impl HadlDashboard {
    /// Creates a new dashboard.
    pub fn new() -> Self {
        Self {
            state: DashboardState::default(),
        }
    }

    /// Process a runtime event and update state.
    pub fn handle_event(&mut self, event: RuntimeEvent) {
        match event {
            RuntimeEvent::Started => {
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::System,
                    "Runtime started".to_string(),
                ));
            }
            RuntimeEvent::NodeEntered(node) => {
                self.state.current_node = Some(node);
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::Node,
                    format!("Entered node {}", node.index()),
                ));
            }
            RuntimeEvent::UserPrompt(prompt) => {
                self.state.prompt = Some(prompt);
                self.state.input.clear();
                self.state.cursor_pos = 0;
                self.state.history_index = None;
            }
            RuntimeEvent::UserInput(value) => {
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::User,
                    value.to_string(),
                ));
                self.state.prompt = None;
            }
            RuntimeEvent::ToolExecuting(desc) => {
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::Tool,
                    desc,
                ));
            }
            RuntimeEvent::ToolComplete(result) => {
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::Result,
                    result.to_string(),
                ));
            }
            RuntimeEvent::PluginExecuting(plugin_type, command) => {
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::Tool,
                    format!("[{}] {}", plugin_type, command),
                ));
            }
            RuntimeEvent::PluginStdout(_plugin_type, content) => {
                // Stream plugin stdout to the log
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::PluginOutput,
                    content,
                ));
            }
            RuntimeEvent::PluginStderr(_plugin_type, content) => {
                // Stream plugin stderr to the log
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::PluginError,
                    content,
                ));
            }
            RuntimeEvent::PluginComplete(result) => {
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::Result,
                    result.to_string(),
                ));
            }
            RuntimeEvent::ReasoningDelta(delta) => {
                self.state.current_reasoning.push_str(&delta);
            }
            RuntimeEvent::Reasoning(content) => {
                if !self.state.current_reasoning.is_empty() {
                    self.state.log_entries.push(LogEntry::new(
                        LogEntryType::Thought,
                        self.state.current_reasoning.clone(),
                    ));
                    self.state.current_reasoning.clear();
                }
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::Thought,
                    content,
                ));
            }
            RuntimeEvent::AssistantDelta(_delta) => {
                // Skip assistant deltas in TUI, they're handled differently
            }
            RuntimeEvent::Completed(result) => {
                self.state.completed = true;
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::Completed,
                    result.to_string(),
                ));
            }
            RuntimeEvent::Error(msg) => {
                self.state.error = Some(msg.clone());
                self.state.log_entries.push(LogEntry::new(
                    LogEntryType::Error,
                    msg,
                ));
            }
        }
    }

    /// Build a display graph with string labels for rendering.
    fn build_display_graph(
        &self,
        graph: &HadlGraph,
    ) -> (DiGraph<String, String>, HashMap<NodeIndex, NodeIndex>) {
        let inner = graph.inner();
        let mut display_graph: DiGraph<String, String> = DiGraph::new();
        let mut idx_map = HashMap::new();

        for n in inner.node_indices() {
            let label = match graph.get_state(n) {
                Some(State::User { prompt, .. }) => {
                    let short = if prompt.len() > 20 {
                        format!("{}...", &prompt[..17])
                    } else {
                        prompt.clone()
                    };
                    format!("U: {}", short)
                }
                Some(State::Tool { description, .. }) => {
                    let short = if description.len() > 20 {
                        format!("{}...", &description[..17])
                    } else {
                        description.clone()
                    };
                    format!("T: {}", short)
                }
                Some(State::Plugin { plugin_type, command, .. }) => {
                    let short = if command.len() > 15 {
                        format!("{}...", &command[..12])
                    } else {
                        command.clone()
                    };
                    format!("P[{}]: {}", plugin_type, short)
                }
                None => "?".to_string(),
            };
            let new_idx = display_graph.add_node(label);
            idx_map.insert(n, new_idx);
        }

        for e in inner.edge_references() {
            if let (Some(&src), Some(&tgt)) = (idx_map.get(&e.source()), idx_map.get(&e.target())) {
                let weight = e.weight();
                let edge_label = format!("{}: {}", 
                    if weight.is_ok() { "ok" } else { "err" },
                    weight.binding
                );
                display_graph.add_edge(src, tgt, edge_label);
            }
        }

        (display_graph, idx_map)
    }

    /// Compute the rendered graph size for layout calculations.
    /// Returns (width, height) of the rendered graph.
    fn compute_graph_size(&self, graph: &HadlGraph) -> (usize, usize) {
        let (display_graph, _) = self.build_display_graph(graph);
        
        if display_graph.node_count() == 0 {
            return (20, 5); // Minimum size for empty graph message
        }
        
        let mut rendered = display_graph.to_ascii();
        rendered.run_simulation();
        let grid = rendered.render_to_grid();
        grid.size()
    }

    /// Calculate adaptive layout constraints based on graph size.
    fn calculate_layout_constraints(&self, total_width: u16, graph_size: (usize, usize)) -> (Constraint, Constraint) {
        let graph_width = graph_size.0 as u16 + 2; // +2 for borders
        let available_width = total_width.saturating_sub(2); // Account for potential margins
        
        // Default 40% allocation
        let default_graph_width = (available_width * DEFAULT_GRAPH_PERCENT) / 100;
        
        // Maximum graph can take (leave MIN_TOT_WIDTH for Train of Thought)
        let max_graph_width = available_width.saturating_sub(MIN_TOT_WIDTH);
        
        if graph_width <= default_graph_width {
            // Graph fits in default 40%, use percentages
            (
                Constraint::Percentage(DEFAULT_GRAPH_PERCENT),
                Constraint::Percentage(100 - DEFAULT_GRAPH_PERCENT),
            )
        } else if graph_width <= max_graph_width {
            // Expand graph, shrink ToT
            (
                Constraint::Length(graph_width),
                Constraint::Min(MIN_TOT_WIDTH),
            )
        } else {
            // Graph needs scrolling - take max available
            (
                Constraint::Length(max_graph_width),
                Constraint::Min(MIN_TOT_WIDTH),
            )
        }
    }

    /// Draw the dashboard UI.
    pub fn draw(&mut self, frame: &mut Frame, graph: &HadlGraph) {
        // Compute and cache graph size if not already cached
        let graph_size = match self.state.cached_graph_size {
            Some(size) => size,
            None => {
                let size = self.compute_graph_size(graph);
                self.state.cached_graph_size = Some(size);
                size
            }
        };

        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(10), Constraint::Length(5)])
            .split(frame.area());

        // Calculate adaptive constraints based on graph size
        let (graph_constraint, tot_constraint) = 
            self.calculate_layout_constraints(main_chunks[0].width, graph_size);

        let top_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([graph_constraint, tot_constraint])
            .split(main_chunks[0]);

        self.draw_graph(frame, top_chunks[0], graph, graph_size);
        self.draw_reasoning(frame, top_chunks[1]);
        self.draw_prompt(frame, main_chunks[1]);
    }

    fn draw_graph(&mut self, frame: &mut Frame, area: Rect, graph: &HadlGraph, graph_size: (usize, usize)) {
        let (display_graph, idx_map) = self.build_display_graph(graph);

        if display_graph.node_count() == 0 {
            let empty_widget = Paragraph::new("(empty graph)")
                .block(Block::default().borders(Borders::ALL).title(" Graph "));
            frame.render_widget(empty_widget, area);
            return;
        }

        let mut rendered = display_graph.to_ascii();
        rendered.run_simulation();

        if let Some(current) = self.state.current_node {
            if let Some(&mapped) = idx_map.get(&current) {
                rendered.set_node_border_color(mapped, Color::Yellow);
                rendered.set_node_text_color(mapped, Color::Yellow);
            }
        }

        let block = Block::default().borders(Borders::ALL);
        let inner_area = block.inner(area);
        
        // Check if scrolling is needed
        let needs_h_scroll = graph_size.0 > inner_area.width as usize;
        let needs_v_scroll = graph_size.1 > inner_area.height as usize;
        
        // Build title with scroll indicators
        let title = if needs_h_scroll || needs_v_scroll {
            let h_indicator = if needs_h_scroll { "↔" } else { "" };
            let v_indicator = if needs_v_scroll { "↕" } else { "" };
            format!(" Graph {} {} ", h_indicator, v_indicator).trim().to_string()
        } else {
            " Graph ".to_string()
        };
        
        let block = Block::default().borders(Borders::ALL).title(title);
        frame.render_widget(block, area);

        // Render the graph with scrolling support
        let grid = rendered.render_to_grid();
        let (grid_width, grid_height) = grid.size();
        
        // Clamp scroll offsets
        let max_scroll_x = grid_width.saturating_sub(inner_area.width as usize) as u16;
        let max_scroll_y = grid_height.saturating_sub(inner_area.height as usize) as u16;
        let scroll_x = self.state.graph_scroll_x.min(max_scroll_x);
        let scroll_y = self.state.graph_scroll_y.min(max_scroll_y);
        
        // Render visible portion of the grid
        for dy in 0..inner_area.height {
            for dx in 0..inner_area.width {
                let gx = dx as usize + scroll_x as usize;
                let gy = dy as usize + scroll_y as usize;
                
                if let Some(cell) = grid.get(gx, gy) {
                    let buf = frame.buffer_mut();
                    let x = inner_area.x + dx;
                    let y = inner_area.y + dy;
                    if x < area.x + area.width && y < area.y + area.height {
                        buf[(x, y)].set_char(cell.char).set_fg(cell.fg);
                    }
                }
            }
        }
    }

    fn draw_reasoning(&self, frame: &mut Frame, area: Rect) {
        let mut lines: Vec<Line> = Vec::new();

        for entry in &self.state.log_entries {
            let style = Style::default().fg(entry.color());
            let prefix = entry.prefix();
            
            // Split content by newlines and add each as a separate line
            for (i, line) in entry.content.lines().enumerate() {
                if i == 0 {
                    // First line gets the prefix
                    lines.push(Line::from(Span::styled(
                        format!("{}{}", prefix, line),
                        style,
                    )));
                } else {
                    // Continuation lines are indented
                    lines.push(Line::from(Span::styled(
                        format!("  {}", line),
                        style,
                    )));
                }
            }
        }

        if !self.state.current_reasoning.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("💭 {}", &self.state.current_reasoning),
                Style::default().fg(Color::DarkGray),
            )));
        }

        let visible_height = area.height.saturating_sub(2) as usize;
        let scroll = if lines.len() > visible_height {
            (lines.len() - visible_height) as u16
        } else {
            0
        };

        let reasoning_widget = Paragraph::new(Text::from(lines))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Train of Thought "),
            )
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0));

        frame.render_widget(reasoning_widget, area);
    }

    fn draw_prompt(&self, frame: &mut Frame, area: Rect) {
        let (title, content, style) = if self.state.completed {
            (
                " Complete ",
                "Press 'q' to exit".to_string(),
                Style::default().fg(Color::Green),
            )
        } else if let Some(error) = &self.state.error {
            (" Error ", error.clone(), Style::default().fg(Color::Red))
        } else if let Some(prompt) = &self.state.prompt {
            // Build input display with cursor
            let (before_cursor, after_cursor) = self.state.input.split_at(self.state.cursor_pos);
            let display = format!("{}\n> {}│{}", prompt, before_cursor, after_cursor);
            (
                " Input ",
                display,
                Style::default(),
            )
        } else {
            (
                " Waiting ",
                "Processing...".to_string(),
                Style::default().fg(Color::Gray),
            )
        };

        let prompt_widget = Paragraph::new(content)
            .block(Block::default().borders(Borders::ALL).title(title))
            .style(style)
            .wrap(Wrap { trim: false });

        frame.render_widget(prompt_widget, area);
    }

    /// Get current user input.
    pub fn get_input(&self) -> &str {
        &self.state.input
    }

    /// Get current cursor position.
    pub fn cursor_pos(&self) -> usize {
        self.state.cursor_pos
    }

    /// Add character to input at cursor position.
    pub fn push_char(&mut self, c: char) {
        self.state.input.insert(self.state.cursor_pos, c);
        self.state.cursor_pos += 1;
    }

    /// Remove character before cursor (backspace).
    pub fn pop_char(&mut self) {
        if self.state.cursor_pos > 0 {
            self.state.cursor_pos -= 1;
            self.state.input.remove(self.state.cursor_pos);
        }
    }

    /// Remove character at cursor (delete).
    pub fn delete_char(&mut self) {
        if self.state.cursor_pos < self.state.input.len() {
            self.state.input.remove(self.state.cursor_pos);
        }
    }

    /// Move cursor left.
    pub fn move_cursor_left(&mut self) {
        if self.state.cursor_pos > 0 {
            self.state.cursor_pos -= 1;
        }
    }

    /// Move cursor right.
    pub fn move_cursor_right(&mut self) {
        if self.state.cursor_pos < self.state.input.len() {
            self.state.cursor_pos += 1;
        }
    }

    /// Move cursor to start of input.
    pub fn move_cursor_home(&mut self) {
        self.state.cursor_pos = 0;
    }

    /// Move cursor to end of input.
    pub fn move_cursor_end(&mut self) {
        self.state.cursor_pos = self.state.input.len();
    }

    /// Navigate to previous history entry (up arrow).
    pub fn history_up(&mut self) {
        if self.state.history.is_empty() {
            return;
        }
        match self.state.history_index {
            None => {
                // Start browsing history, save current input
                self.state.history_draft = self.state.input.clone();
                self.state.history_index = Some(self.state.history.len() - 1);
                self.state.input = self.state.history[self.state.history.len() - 1].clone();
            }
            Some(idx) if idx > 0 => {
                self.state.history_index = Some(idx - 1);
                self.state.input = self.state.history[idx - 1].clone();
            }
            _ => {}
        }
        self.state.cursor_pos = self.state.input.len();
    }

    /// Navigate to next history entry (down arrow).
    pub fn history_down(&mut self) {
        match self.state.history_index {
            Some(idx) => {
                if idx + 1 < self.state.history.len() {
                    self.state.history_index = Some(idx + 1);
                    self.state.input = self.state.history[idx + 1].clone();
                } else {
                    // Return to draft input
                    self.state.history_index = None;
                    self.state.input = self.state.history_draft.clone();
                    self.state.history_draft.clear();
                }
                self.state.cursor_pos = self.state.input.len();
            }
            None => {}
        }
    }

    /// Clear input buffer.
    pub fn clear_input(&mut self) {
        self.state.input.clear();
        self.state.cursor_pos = 0;
    }

    /// Take the current input (moves it out) and add to history.
    pub fn take_input(&mut self) -> String {
        let input = std::mem::take(&mut self.state.input);
        if !input.is_empty() {
            self.state.history.push(input.clone());
        }
        self.state.cursor_pos = 0;
        self.state.history_index = None;
        self.state.history_draft.clear();
        input
    }

    // === Graph Scroll Navigation ===

    /// Scroll graph left.
    pub fn scroll_graph_left(&mut self) {
        self.state.graph_scroll_x = self.state.graph_scroll_x.saturating_sub(2);
    }

    /// Scroll graph right.
    pub fn scroll_graph_right(&mut self) {
        self.state.graph_scroll_x = self.state.graph_scroll_x.saturating_add(2);
    }

    /// Scroll graph up.
    pub fn scroll_graph_up(&mut self) {
        self.state.graph_scroll_y = self.state.graph_scroll_y.saturating_sub(1);
    }

    /// Scroll graph down.
    pub fn scroll_graph_down(&mut self) {
        self.state.graph_scroll_y = self.state.graph_scroll_y.saturating_add(1);
    }

    /// Center the graph scroll on the current node.
    /// Call this when the current node changes to keep it visible.
    pub fn center_on_current_node(&mut self, _graph: &HadlGraph, viewport_size: (u16, u16)) {
        if self.state.current_node.is_none() || self.state.cached_graph_size.is_none() {
            return;
        }
        
        // For now, just reset scroll to origin when node changes
        // A more sophisticated implementation would compute node position
        // and center the viewport on it
        let (graph_w, graph_h) = self.state.cached_graph_size.unwrap();
        let (vp_w, vp_h) = viewport_size;
        
        // If graph fits in viewport, no scrolling needed
        if graph_w <= vp_w as usize && graph_h <= vp_h as usize {
            self.state.graph_scroll_x = 0;
            self.state.graph_scroll_y = 0;
        }
        // Otherwise, keep current scroll position (user may have scrolled)
    }

    /// Check if dashboard is waiting for input.
    pub fn needs_input(&self) -> bool {
        self.state.prompt.is_some() && !self.state.completed
    }

    /// Check if runtime has completed.
    pub fn is_completed(&self) -> bool {
        self.state.completed
    }

    /// Get a reference to the dashboard state (for testing).
    pub fn state(&self) -> &DashboardState {
        &self.state
    }
}

impl Default for HadlDashboard {
    fn default() -> Self {
        Self::new()
    }
}

/// Initialize the terminal for TUI mode.
pub fn init_terminal() -> io::Result<Terminal<ratatui::backend::CrosstermBackend<io::Stdout>>> {
    enable_raw_mode()?;
    stdout().execute(EnterAlternateScreen)?;
    let backend = ratatui::backend::CrosstermBackend::new(stdout());
    Terminal::new(backend)
}

/// Restore the terminal to normal mode.
pub fn restore_terminal() -> io::Result<()> {
    disable_raw_mode()?;
    stdout().execute(LeaveAlternateScreen)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use graph::SchemaType;

    #[test]
    fn test_dashboard_creation() {
        let dashboard = HadlDashboard::new();
        assert!(!dashboard.is_completed());
        assert!(!dashboard.needs_input());
    }

    #[test]
    fn test_event_handling() {
        let mut dashboard = HadlDashboard::new();

        dashboard.handle_event(RuntimeEvent::Started);
        assert!(!dashboard.state.log_entries.is_empty());

        dashboard.handle_event(RuntimeEvent::UserPrompt("Test prompt".to_string()));
        assert!(dashboard.needs_input());
        assert_eq!(dashboard.state.prompt, Some("Test prompt".to_string()));
    }

    #[test]
    fn test_graph_building() {
        use graph::{Arg, Edge};
        
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Hello", vec![], SchemaType::string());
        let s2 = graph.add_tool(
            "Do something",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::object(std::collections::HashMap::new()),
        );
        graph.connect(s1, s2, Edge::ok("input"));

        let dashboard = HadlDashboard::new();
        let (display_graph, idx_map) = dashboard.build_display_graph(&graph);

        assert_eq!(display_graph.node_count(), 2);
        assert_eq!(display_graph.edge_count(), 1);
        assert!(idx_map.contains_key(&s1));
        assert!(idx_map.contains_key(&s2));
    }
}
