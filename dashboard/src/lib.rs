//! Event-driven TUI dashboard for HADL programs.
//!
//! Displays a log of runtime events and handles user input.
//! Graph visualization has been removed — the dashboard is purely event-driven.

use std::io;

use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::execute;
use ratatui::prelude::*;
use ratatui::widgets::*;
use tokio::sync::mpsc;

use types::RuntimeEvent;

// ---------------------------------------------------------------------------
// Dashboard state
// ---------------------------------------------------------------------------

/// Log entry with a category and message.
#[derive(Debug, Clone)]
pub struct LogEntry {
    pub category: String,
    pub message: String,
    pub style: Style,
}

/// Dashboard state updated by runtime events.
pub struct DashboardState {
    pub log_entries: Vec<LogEntry>,
    pub prompt: Option<String>,
    pub input: String,
    pub error: Option<String>,
    pub finished: bool,
    pub scroll: u16,
    /// Current expression being evaluated (for instruction pointer).
    pub current_expr_description: Option<String>,
}

impl DashboardState {
    pub fn new() -> Self {
        Self {
            log_entries: Vec::new(),
            prompt: None,
            input: String::new(),
            error: None,
            finished: false,
            scroll: 0,
            current_expr_description: None,
        }
    }

    /// Process a runtime event.
    pub fn handle_event(&mut self, event: RuntimeEvent) {
        match event {
            RuntimeEvent::Started => {
                self.log("system", "Runtime started", Style::default().fg(Color::Green));
            }
            RuntimeEvent::WorkflowEntered(name) => {
                self.log("workflow", &format!("Entered: {name}"), Style::default().fg(Color::Cyan));
            }
            RuntimeEvent::ExprEvaluating(desc) => {
                self.log("eval", &desc, Style::default().fg(Color::DarkGray));
            }
            RuntimeEvent::ExprStarted { description, .. } => {
                self.current_expr_description = Some(description);
            }
            RuntimeEvent::UserPrompt(prompt) => {
                self.prompt = Some(prompt.clone());
                self.log("user", &prompt, Style::default().fg(Color::Yellow));
            }
            RuntimeEvent::UserInput(val) => {
                self.prompt = None;
                self.log("input", &format!("{val}"), Style::default().fg(Color::White));
            }
            RuntimeEvent::ToolExecuting(desc) => {
                self.log("tool", &format!("Executing: {desc}"), Style::default().fg(Color::Blue));
            }
            RuntimeEvent::ToolComplete(val) => {
                self.log("tool", &format!("Complete: {val}"), Style::default().fg(Color::Green));
            }
            RuntimeEvent::ReasoningDelta(delta) => {
                self.log("think", &delta, Style::default().fg(Color::DarkGray).add_modifier(Modifier::ITALIC));
            }
            RuntimeEvent::Reasoning(text) => {
                self.log("reason", &text, Style::default().fg(Color::DarkGray));
            }
            RuntimeEvent::AssistantDelta(delta) => {
                self.log("assist", &delta, Style::default().fg(Color::White));
            }
            RuntimeEvent::Completed(val) => {
                self.log("done", &format!("Result: {val}"), Style::default().fg(Color::Green).add_modifier(Modifier::BOLD));
                self.finished = true;
            }
            RuntimeEvent::Error(err) => {
                self.error = Some(err.clone());
                self.log("error", &err, Style::default().fg(Color::Red).add_modifier(Modifier::BOLD));
                self.finished = true;
            }
        }
    }

    fn log(&mut self, category: &str, message: &str, style: Style) {
        self.log_entries.push(LogEntry {
            category: category.to_string(),
            message: message.to_string(),
            style,
        });
    }
}

// ---------------------------------------------------------------------------
// TUI rendering
// ---------------------------------------------------------------------------

/// Render the dashboard to a frame.
pub fn render(state: &DashboardState, frame: &mut Frame) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(3),
        ])
        .split(frame.area());

    // Log panel
    let lines: Vec<Line> = state.log_entries.iter().map(|e| {
        Line::from(vec![
            Span::styled(format!("[{}] ", e.category), Style::default().fg(Color::DarkGray)),
            Span::styled(&e.message, e.style),
        ])
    }).collect();

    let log_widget = Paragraph::new(Text::from(lines))
        .block(Block::default().title(" Log ").borders(Borders::ALL))
        .wrap(Wrap { trim: false })
        .scroll((state.scroll, 0));
    frame.render_widget(log_widget, chunks[0]);

    // Input panel
    let input_text = if let Some(prompt) = &state.prompt {
        format!("{prompt} > {}", state.input)
    } else if state.finished {
        "Press q to quit".to_string()
    } else {
        state.input.clone()
    };

    let input_widget = Paragraph::new(input_text)
        .block(Block::default().title(" Input ").borders(Borders::ALL));
    frame.render_widget(input_widget, chunks[1]);
}

/// Run the TUI event loop.
pub async fn run_tui(
    mut event_rx: mpsc::UnboundedReceiver<RuntimeEvent>,
    input_tx: mpsc::UnboundedSender<String>,
) -> io::Result<()> {
    terminal::enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut state = DashboardState::new();

    loop {
        terminal.draw(|f| render(&state, f))?;

        // Poll for terminal events (key presses) with a short timeout
        if event::poll(std::time::Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                match key.code {
                    KeyCode::Char('q') if state.finished || key.modifiers.contains(KeyModifiers::CONTROL) => {
                        break;
                    }
                    KeyCode::Enter if state.prompt.is_some() => {
                        let input = std::mem::take(&mut state.input);
                        let _ = input_tx.send(input);
                    }
                    KeyCode::Backspace => {
                        state.input.pop();
                    }
                    KeyCode::Char(c) => {
                        state.input.push(c);
                    }
                    KeyCode::Up => {
                        state.scroll = state.scroll.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        state.scroll = state.scroll.saturating_add(1);
                    }
                    _ => {}
                }
            }
        }

        // Drain runtime events
        while let Ok(evt) = event_rx.try_recv() {
            state.handle_event(evt);
        }
    }

    terminal::disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(())
}
