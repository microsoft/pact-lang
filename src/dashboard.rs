//! TUI dashboard for visualizing HADL execution.

use crate::graph::{Edge, HadlGraph, State};
use crate::runtime::RuntimeEvent;
use ascii_petgraph::AsciiGraphExt;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::ExecutableCommand;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use std::collections::HashMap;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame, Terminal,
};
use std::io::{self, stdout};

/// Dashboard state for rendering.
#[derive(Default)]
pub struct DashboardState {
    /// Current node being executed.
    pub current_node: Option<NodeIndex>,
    /// Train-of-thought log lines.
    pub reasoning_log: Vec<String>,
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
                self.state.reasoning_log.push("Runtime started...".to_string());
            }
            RuntimeEvent::NodeEntered(node) => {
                self.state.current_node = Some(node);
                self.state.reasoning_log.push(format!("Entering node {}", node.index()));
            }
            RuntimeEvent::UserPrompt(prompt) => {
                self.state.prompt = Some(prompt);
                self.state.input.clear();
            }
            RuntimeEvent::UserInput(value) => {
                self.state.reasoning_log.push(format!("User input: {}", value));
                self.state.prompt = None;
            }
            RuntimeEvent::ToolExecuting(desc) => {
                self.state.reasoning_log.push(format!("Executing tool: {}", desc));
            }
            RuntimeEvent::ToolComplete(result) => {
                self.state.reasoning_log.push(format!("Tool result: {}", result));
            }
            RuntimeEvent::ReasoningDelta(delta) => {
                self.state.current_reasoning.push_str(&delta);
            }
            RuntimeEvent::Reasoning(content) => {
                if !self.state.current_reasoning.is_empty() {
                    self.state.reasoning_log.push(self.state.current_reasoning.clone());
                    self.state.current_reasoning.clear();
                }
                self.state.reasoning_log.push(format!("[Thought] {}", content));
            }
            RuntimeEvent::AssistantDelta(delta) => {
                self.state.reasoning_log.push(format!("Assistant: {}", delta));
            }
            RuntimeEvent::Completed(result) => {
                self.state.completed = true;
                self.state.reasoning_log.push(format!("Completed: {}", result));
            }
            RuntimeEvent::Error(msg) => {
                self.state.error = Some(msg.clone());
                self.state.reasoning_log.push(format!("Error: {}", msg));
            }
        }
    }

    /// Build a display graph with string labels for rendering.
    fn build_display_graph(&self, graph: &HadlGraph) -> (DiGraph<String, String>, HashMap<NodeIndex, NodeIndex>) {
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
        // Layout: top row (graph + reasoning) and bottom row (prompt)
        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(10), Constraint::Length(5)])
            .split(frame.area());

        let top_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
            .split(main_chunks[0]);

        // Graph widget (top-left)
        self.draw_graph(frame, top_chunks[0], graph);

        // Train-of-thought widget (top-right)
        self.draw_reasoning(frame, top_chunks[1]);

        // Prompt widget (bottom)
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

        // Highlight current node using the color API
        if let Some(current) = self.state.current_node {
            if let Some(&mapped) = idx_map.get(&current) {
                rendered.set_node_border_color(mapped, Color::Yellow);
                rendered.set_node_text_color(mapped, Color::Yellow);
            }
        }

        // Render in a block with title
        let inner_area = Block::default()
            .borders(Borders::ALL)
            .title(" Graph ")
            .inner(area);
        frame.render_widget(Block::default().borders(Borders::ALL).title(" Graph "), area);
        frame.render_widget(rendered.widget(), inner_area);
    }

    fn draw_reasoning(&self, frame: &mut Frame, area: Rect) {
        let mut lines: Vec<Line> = self.state.reasoning_log
            .iter()
            .map(|s| Line::from(s.as_str()))
            .collect();

        // Add current streaming reasoning if any
        if !self.state.current_reasoning.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("💭 {}", &self.state.current_reasoning),
                Style::default().fg(Color::Cyan),
            )));
        }

        // Auto-scroll to bottom
        let visible_height = area.height.saturating_sub(2) as usize;
        let scroll = if lines.len() > visible_height {
            (lines.len() - visible_height) as u16
        } else {
            0
        };

        let reasoning_widget = Paragraph::new(Text::from(lines))
            .block(Block::default().borders(Borders::ALL).title(" Train of Thought "))
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0));

        frame.render_widget(reasoning_widget, area);
    }

    fn draw_prompt(&self, frame: &mut Frame, area: Rect) {
        let (title, content, style) = if self.state.completed {
            (" Complete ", "Press 'q' to exit".to_string(), Style::default().fg(Color::Green))
        } else if let Some(error) = &self.state.error {
            (" Error ", error.clone(), Style::default().fg(Color::Red))
        } else if let Some(prompt) = &self.state.prompt {
            (" Input ", format!("{}\n> {}_", prompt, self.state.input), Style::default())
        } else {
            (" Waiting ", "Processing...".to_string(), Style::default().fg(Color::Gray))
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
    use crate::graph::Edge;
    use serde_json::json;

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
        assert!(!dashboard.state.reasoning_log.is_empty());
        
        dashboard.handle_event(RuntimeEvent::UserPrompt("Test prompt".to_string()));
        assert!(dashboard.needs_input());
        assert_eq!(dashboard.state.prompt, Some("Test prompt".to_string()));
    }

    #[test]
    fn test_graph_building() {
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Hello", json!({"type": "string"}));
        let s2 = graph.add_tool("Do something", json!({"type": "object"}));
        graph.connect(s1, s2, Edge::Ok);

        let dashboard = HadlDashboard::new();
        let (display_graph, idx_map) = dashboard.build_display_graph(&graph);
        
        assert_eq!(display_graph.node_count(), 2);
        assert_eq!(display_graph.edge_count(), 1);
        assert!(idx_map.contains_key(&s1));
        assert!(idx_map.contains_key(&s2));
    }
}
