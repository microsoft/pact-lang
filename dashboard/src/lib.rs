//! TUI dashboard for visualizing HADL execution.

use ascii_petgraph::AsciiGraphExt;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use crossterm::ExecutableCommand;
use graph::{Edge, HadlGraph, State};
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
        }
    }
}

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
    /// Scroll offset for reasoning log.
    pub scroll_offset: u16,
    /// Whether the runtime has completed.
    pub completed: bool,
    /// Last error message.
    pub error: Option<String>,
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
                None => "?".to_string(),
            };
            let new_idx = display_graph.add_node(label);
            idx_map.insert(n, new_idx);
        }

        for e in inner.edge_references() {
            if let (Some(&src), Some(&tgt)) = (idx_map.get(&e.source()), idx_map.get(&e.target())) {
                let edge_label = match e.weight() {
                    Edge::Ok => "ok",
                    Edge::Err => "err",
                };
                display_graph.add_edge(src, tgt, edge_label.to_string());
            }
        }

        (display_graph, idx_map)
    }

    /// Draw the dashboard UI.
    pub fn draw(&self, frame: &mut Frame, graph: &HadlGraph) {
        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(10), Constraint::Length(5)])
            .split(frame.area());

        let top_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
            .split(main_chunks[0]);

        self.draw_graph(frame, top_chunks[0], graph);
        self.draw_reasoning(frame, top_chunks[1]);
        self.draw_prompt(frame, main_chunks[1]);
    }

    fn draw_graph(&self, frame: &mut Frame, area: Rect, graph: &HadlGraph) {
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

        let inner_area = Block::default()
            .borders(Borders::ALL)
            .title(" Graph ")
            .inner(area);
        frame.render_widget(
            Block::default().borders(Borders::ALL).title(" Graph "),
            area,
        );
        frame.render_widget(rendered.widget(), inner_area);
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
            (
                " Input ",
                format!("{}\n> {}_", prompt, self.state.input),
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

    /// Add character to input.
    pub fn push_char(&mut self, c: char) {
        self.state.input.push(c);
    }

    /// Remove last character from input.
    pub fn pop_char(&mut self) {
        self.state.input.pop();
    }

    /// Clear input buffer.
    pub fn clear_input(&mut self) {
        self.state.input.clear();
    }

    /// Take the current input (moves it out).
    pub fn take_input(&mut self) -> String {
        std::mem::take(&mut self.state.input)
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
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Hello", SchemaType::string());
        let s2 = graph.add_tool("Do something", SchemaType::object(std::collections::HashMap::new()));
        graph.connect(s1, s2, Edge::Ok);

        let dashboard = HadlDashboard::new();
        let (display_graph, idx_map) = dashboard.build_display_graph(&graph);

        assert_eq!(display_graph.node_count(), 2);
        assert_eq!(display_graph.edge_count(), 1);
        assert!(idx_map.contains_key(&s1));
        assert!(idx_map.contains_key(&s2));
    }
}
