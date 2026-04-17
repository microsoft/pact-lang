//! TUI dashboard for HADL programs.
//!
//! Three-panel layout:
//! - Left: workflow source code with instruction pointer
//! - Right: train of thought (streaming reasoning)
//! - Bottom: user input prompt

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

/// Dashboard state updated by runtime events.
pub struct DashboardState {
    /// Source code lines for the code panel.
    source_lines: Vec<String>,
    /// Current instruction pointer line (0-indexed), if known.
    current_line: Option<usize>,
    /// Byte offsets for each source line (for span → line mapping).
    line_offsets: Vec<usize>,
    /// Train of thought / reasoning text (streaming).
    reasoning: String,
    /// Current tool/agent description being executed.
    current_tool: Option<String>,
    /// User prompt waiting for input.
    prompt: Option<String>,
    /// Current user input text.
    input: String,
    /// Last result or error.
    status: Option<String>,
    /// Whether execution has finished.
    finished: bool,
    /// Scroll offset for source panel.
    source_scroll: u16,
    /// Scroll offset for reasoning panel.
    reasoning_scroll: u16,
}

impl DashboardState {
    pub fn new(source: &str) -> Self {
        let source_lines: Vec<String> = source.lines().map(|l| l.to_string()).collect();
        // Build byte offset table for span → line mapping
        let mut line_offsets = Vec::with_capacity(source_lines.len());
        let mut offset = 0;
        for line in &source_lines {
            line_offsets.push(offset);
            offset += line.len() + 1; // +1 for newline
        }
        Self {
            source_lines,
            current_line: None,
            line_offsets,
            reasoning: String::new(),
            current_tool: None,
            prompt: None,
            input: String::new(),
            status: None,
            finished: false,
            source_scroll: 0,
            reasoning_scroll: 0,
        }
    }

    /// Convert a byte offset to a line number.
    fn byte_to_line(&self, byte_offset: usize) -> usize {
        self.line_offsets
            .iter()
            .rposition(|&off| off <= byte_offset)
            .unwrap_or(0)
    }

    /// Process a runtime event.
    pub fn handle_event(&mut self, event: RuntimeEvent) {
        match event {
            RuntimeEvent::Started => {
                self.status = Some("Running...".to_string());
            }
            RuntimeEvent::WorkflowEntered(name) => {
                self.status = Some(format!("workflow {name}"));
            }
            RuntimeEvent::ExprStarted { start, description, .. } => {
                self.current_line = Some(self.byte_to_line(start));
                self.current_tool = Some(description);
                // Clear reasoning for new expression
                self.reasoning.clear();
                self.reasoning_scroll = 0;
                // Auto-scroll source to keep IP visible
                if let Some(line) = self.current_line {
                    self.source_scroll = line.saturating_sub(3) as u16;
                }
            }
            RuntimeEvent::ExprEvaluating(desc) => {
                self.current_tool = Some(desc);
            }
            RuntimeEvent::UserPrompt(prompt) => {
                self.prompt = Some(prompt.clone());
                self.reasoning = format!("Waiting for input:\n\n{prompt}");
            }
            RuntimeEvent::UserInput(val) => {
                self.prompt = None;
                self.reasoning = format!("→ {val}");
            }
            RuntimeEvent::Say(msg) => {
                self.reasoning = msg;
            }
            RuntimeEvent::ToolExecuting(desc) => {
                self.current_tool = Some(desc.clone());
                self.reasoning = format!("Calling tool...\n\n{desc}");
            }
            RuntimeEvent::ToolComplete(val) => {
                self.reasoning = format!("{val}");
                self.current_tool = None;
            }
            RuntimeEvent::ReasoningDelta(delta) => {
                self.reasoning.push_str(&delta);
            }
            RuntimeEvent::Reasoning(text) => {
                self.reasoning = text;
            }
            RuntimeEvent::AssistantDelta(delta) => {
                self.reasoning.push_str(&delta);
            }
            RuntimeEvent::PolicyInstalled(name) => {
                self.status = Some(format!("Policy installed: {name}"));
                self.reasoning = format!("Gradual policy '{name}' compiled and activated.");
            }
            RuntimeEvent::Completed(val) => {
                self.status = Some(format!("Done: {val}"));
                self.current_line = None;
                self.current_tool = None;
                self.finished = true;
            }
            RuntimeEvent::Error(err) => {
                self.status = Some(format!("Error: {err}"));
                self.finished = true;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// TUI rendering
// ---------------------------------------------------------------------------

/// Render the 3-panel dashboard.
pub fn render(state: &DashboardState, frame: &mut Frame) {
    // Main layout: [top panels] [bottom input]
    let main = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(5), Constraint::Length(3)])
        .split(frame.area());

    // Top: [source code | train of thought]
    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(main[0]);

    // --- Source code panel (left) ---
    let source_area = top[0];
    // Available width: panel width minus borders (2) minus line number (4) minus marker (2)
    let code_width = (source_area.width as usize).saturating_sub(8);

    let mut source_lines: Vec<Line> = Vec::new();
    for (i, line) in state.source_lines.iter().enumerate() {
        let is_current = state.current_line == Some(i);
        let marker = if is_current { "► " } else { "  " };
        let line_style = if is_current {
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let num_style = Style::default().fg(Color::DarkGray);
        let wrap_style = Style::default().fg(Color::DarkGray);

        if code_width > 0 && line.len() > code_width {
            // First line: line number + marker + first chunk
            source_lines.push(Line::from(vec![
                Span::styled(format!("{:>3} ", i + 1), num_style),
                Span::styled(marker, if is_current { Style::default().fg(Color::Yellow) } else { num_style }),
                Span::styled(&line[..code_width], line_style),
            ]));
            // Continuation lines: blank gutter + ↩ + next chunk
            let mut pos = code_width;
            while pos < line.len() {
                let end = (pos + code_width.saturating_sub(1)).min(line.len());
                source_lines.push(Line::from(vec![
                    Span::styled("    ", num_style),    // blank line number
                    Span::styled("↩ ", wrap_style),     // wrap indicator
                    Span::styled(&line[pos..end], line_style),
                ]));
                pos = end;
            }
        } else {
            source_lines.push(Line::from(vec![
                Span::styled(format!("{:>3} ", i + 1), num_style),
                Span::styled(marker, if is_current { Style::default().fg(Color::Yellow) } else { num_style }),
                Span::styled(line.as_str(), line_style),
            ]));
        }
    }

    let title = match &state.status {
        Some(s) => format!(" Source — {s} "),
        None => " Source ".to_string(),
    };
    let source_widget = Paragraph::new(Text::from(source_lines))
        .block(Block::default().title(title).borders(Borders::ALL).border_style(Style::default().fg(Color::Cyan)))
        .scroll((state.source_scroll, 0));
    frame.render_widget(source_widget, top[0]);

    // --- Train of thought panel (right) ---
    let tool_title = match &state.current_tool {
        Some(desc) => {
            let short = if desc.len() > 40 { &desc[..40] } else { desc.as_str() };
            format!(" Reasoning — {short} ")
        }
        None => " Reasoning ".to_string(),
    };

    let reasoning_text = if state.reasoning.is_empty() {
        if state.current_tool.is_some() {
            "Executing...".to_string()
        } else if state.finished {
            "Done.".to_string()
        } else {
            String::new()
        }
    } else {
        state.reasoning.clone()
    };

    let reasoning_widget = Paragraph::new(reasoning_text)
        .block(Block::default().title(tool_title).borders(Borders::ALL).border_style(Style::default().fg(Color::Blue)))
        .wrap(Wrap { trim: false })
        .scroll((state.reasoning_scroll, 0));
    frame.render_widget(reasoning_widget, top[1]);

    // --- Input panel (bottom) ---
    let input_text = if let Some(prompt) = &state.prompt {
        format!("► {prompt} > {}", state.input)
    } else if state.finished {
        "Press q to quit".to_string()
    } else {
        "Running...".to_string()
    };

    let input_style = if state.prompt.is_some() {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let input_widget = Paragraph::new(input_text)
        .style(input_style)
        .block(Block::default().title(" Input ").borders(Borders::ALL));
    frame.render_widget(input_widget, main[1]);
}

/// Run the TUI event loop.
pub async fn run_tui(
    mut event_rx: mpsc::UnboundedReceiver<RuntimeEvent>,
    input_tx: mpsc::UnboundedSender<String>,
    source: String,
) -> io::Result<()> {
    terminal::enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut state = DashboardState::new(&source);

    loop {
        terminal.draw(|f| render(&state, f))?;

        if event::poll(std::time::Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                match key.code {
                    KeyCode::Char('q') if state.finished || key.modifiers.contains(KeyModifiers::CONTROL) => {
                        break;
                    }
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        break;
                    }
                    KeyCode::Esc => {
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
                        state.source_scroll = state.source_scroll.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        state.source_scroll = state.source_scroll.saturating_add(1);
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
