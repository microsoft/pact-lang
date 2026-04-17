//! UserComm — bidirectional communication between agents and the user.
//!
//! Agents send events (many → one user), the user sends replies (one → agents).
//! Three implementations:
//! - `StdinComm` — headless: events to stderr, input from stdin
//! - `TranscriptComm` — transcript mode: events to Vec, input from file
//! - `TuiComm` — TUI mode: events to dashboard via channel, input from TUI

use std::sync::Mutex;

use async_trait::async_trait;
use tokio::sync::mpsc;

use types::{RuntimeError, RuntimeEvent};

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// Bidirectional communication between the interpreter (agents) and the user.
///
/// Many agents can send events (via `send`). The user replies via `recv`.
#[async_trait]
pub trait UserComm: Send + Sync {
    /// Send an event from an agent to the user.
    fn send(&self, agent_id: &str, event: RuntimeEvent);

    /// Wait for user input (blocks until the user replies).
    async fn recv(&self) -> Result<String, RuntimeError>;

    /// Send a prompt and wait for the user's reply.
    async fn prompt(&self, agent_id: &str, message: &str) -> Result<String, RuntimeError> {
        self.send(agent_id, RuntimeEvent::UserPrompt(message.to_string()));
        self.recv().await
    }
}

// ---------------------------------------------------------------------------
// StdinComm — headless mode
// ---------------------------------------------------------------------------

/// Headless communication: events printed to stderr, input read from stdin.
pub struct StdinComm;

#[async_trait]
impl UserComm for StdinComm {
    fn send(&self, _agent_id: &str, event: RuntimeEvent) {
        match &event {
            RuntimeEvent::UserPrompt(msg) => eprint!("{msg}\n> "),
            RuntimeEvent::Say(msg) => println!("{msg}"),
            RuntimeEvent::ToolExecuting(desc) => eprintln!("[tool] {desc}"),
            RuntimeEvent::ToolComplete(val) => eprintln!("[done] {val}"),
            RuntimeEvent::Error(err) => eprintln!("[error] {err}"),
            RuntimeEvent::Completed(val) => eprintln!("[completed] {val}"),
            _ => {}
        }
    }

    async fn recv(&self) -> Result<String, RuntimeError> {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)
            .map_err(|e| RuntimeError::Input(e.to_string()))?;
        Ok(line.trim_end().to_string())
    }
}

// ---------------------------------------------------------------------------
// TranscriptComm — file-based I/O
// ---------------------------------------------------------------------------

/// Transcript communication: events collected in a log, input from pre-loaded lines.
pub struct TranscriptComm {
    /// Pre-loaded input lines (reversed — pop from end).
    lines: Mutex<Vec<String>>,
    /// Collected events for logging.
    events: Mutex<Vec<RuntimeEvent>>,
}

impl TranscriptComm {
    /// Create from a transcript file (newline-separated user inputs).
    pub fn from_file(path: &std::path::Path) -> Result<Self, String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read transcript {}: {e}", path.display()))?;
        let mut lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();
        lines.reverse();
        Ok(Self {
            lines: Mutex::new(lines),
            events: Mutex::new(Vec::new()),
        })
    }

    /// Get the collected events (for writing to log file).
    pub fn take_events(&self) -> Vec<RuntimeEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

#[async_trait]
impl UserComm for TranscriptComm {
    fn send(&self, _agent_id: &str, event: RuntimeEvent) {
        self.events.lock().unwrap().push(event);
    }

    async fn recv(&self) -> Result<String, RuntimeError> {
        let mut lines = self.lines.lock().unwrap();
        match lines.pop() {
            Some(line) => {
                eprintln!("[transcript] > {line}");
                Ok(line)
            }
            None => Err(RuntimeError::Input("transcript EOF".to_string())),
        }
    }
}

// ---------------------------------------------------------------------------
// TuiComm — TUI dashboard mode
// ---------------------------------------------------------------------------

/// TUI communication: events forwarded to dashboard, input received from TUI.
pub struct TuiComm {
    /// Events sent to the dashboard (many agents → dashboard).
    event_tx: mpsc::UnboundedSender<RuntimeEvent>,
    /// User input received from the dashboard (one user → agents).
    input_rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<String>>,
}

impl TuiComm {
    /// Create a TuiComm pair: returns (TuiComm, event_rx, input_tx).
    ///
    /// - `event_rx`: dashboard reads events from this
    /// - `input_tx`: dashboard sends user input to this
    pub fn new() -> (
        Self,
        mpsc::UnboundedReceiver<RuntimeEvent>,
        mpsc::UnboundedSender<String>,
    ) {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let (input_tx, input_rx) = mpsc::unbounded_channel();
        (
            Self {
                event_tx,
                input_rx: tokio::sync::Mutex::new(input_rx),
            },
            event_rx,
            input_tx,
        )
    }
}

#[async_trait]
impl UserComm for TuiComm {
    fn send(&self, _agent_id: &str, event: RuntimeEvent) {
        let _ = self.event_tx.send(event);
    }

    async fn recv(&self) -> Result<String, RuntimeError> {
        self.input_rx
            .lock()
            .await
            .recv()
            .await
            .ok_or_else(|| RuntimeError::Input("TUI input channel closed".into()))
    }
}
