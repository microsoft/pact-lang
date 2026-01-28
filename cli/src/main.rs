//! HADL CLI - Command-line interface for running HADL graphs.

use clap::{Parser, Subcommand};
use crossterm::event::{self as crossterm_event, Event as CrosstermEvent, KeyCode, KeyEventKind};
use dashboard::{init_terminal, restore_terminal, HadlDashboard};
use graph::{Edge, HadlGraph};
use runtime::{HadlRuntime, InputProvider, RuntimeError};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Mutex};
use types::{HadlJson, RuntimeEvent};

#[derive(Parser)]
#[command(name = "hadl")]
#[command(about = "HADL - Hierarchical Agent Dataflow Language")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run with interactive TUI dashboard
    Tui {
        /// Log file for JSON output
        #[arg(short, long)]
        log: Option<PathBuf>,
    },
    /// Run without TUI (headless mode)
    Run {
        /// Transcript file with newline-separated user inputs
        #[arg(short, long)]
        input: Option<PathBuf>,
        /// Log file for JSON output
        #[arg(short, long)]
        log: Option<PathBuf>,
    },
}

/// A log entry for the JSON log file.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct LogEntry {
    id: Option<usize>,
    #[serde(rename = "type")]
    entry_type: String,
    msg: String,
}

/// Logger that writes JSON entries to a file.
/// Wrapped in Arc<Mutex<>> for future parallelism.
struct JsonLogger {
    entries: Mutex<Vec<LogEntry>>,
    path: PathBuf,
}

impl JsonLogger {
    fn new(path: PathBuf) -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            path,
        }
    }

    /// Log a transition with state ID.
    async fn log_transition(&self, state: Option<usize>, entry_type: &str, msg: &str) {
        let entry = LogEntry {
            id: state,
            entry_type: entry_type.to_string(),
            msg: msg.to_string(),
        };
        self.entries.lock().await.push(entry);
    }

    /// Log an error with state context from StatefulError.
    async fn log_error(&self, state: Option<usize>, msg: &str) {
        let entry = LogEntry {
            id: state,
            entry_type: "error".to_string(),
            msg: msg.to_string(),
        };
        self.entries.lock().await.push(entry);
    }

    async fn write(&self) -> std::io::Result<()> {
        let entries = self.entries.lock().await;
        let json = serde_json::to_string_pretty(&*entries)?;
        let mut file = File::create(&self.path)?;
        file.write_all(json.as_bytes())?;
        Ok(())
    }
}

/// Trait for errors that can be logged.
trait LoggableError: std::fmt::Display {
    /// Get the state where this error occurred.
    fn error_state(&self) -> Option<usize> {
        None
    }

    /// Log this error to the provided logger.
    async fn log_to(&self, logger: &JsonLogger) {
        logger.log_error(self.error_state(), &self.to_string()).await;
    }
}

// Implement for all error types we use
impl LoggableError for runtime::RuntimeError {}
impl LoggableError for Box<dyn std::error::Error> {}
impl LoggableError for std::io::Error {}
impl LoggableError for copilot_sdk::CopilotError {}

impl LoggableError for runtime::StatefulError {
    fn error_state(&self) -> Option<usize> {
        self.state()
    }
}

/// TUI-based input provider that uses channels for async input.
struct TuiInputProvider {
    input_rx: Arc<Mutex<mpsc::UnboundedReceiver<String>>>,
    prompt_tx: mpsc::UnboundedSender<String>,
}

#[async_trait::async_trait]
impl InputProvider for TuiInputProvider {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        let _ = self.prompt_tx.send(message.to_string());
        let mut rx = self.input_rx.lock().await;
        rx.recv()
            .await
            .ok_or_else(|| RuntimeError::Input("Input channel closed".to_string()))
    }
}

/// Transcript-based input provider that reads from a file.
struct TranscriptInputProvider {
    lines: Mutex<VecDeque<String>>,
}

impl TranscriptInputProvider {
    fn new(lines: Vec<String>) -> Self {
        Self {
            lines: Mutex::new(VecDeque::from(lines)),
        }
    }
}

#[async_trait::async_trait]
impl InputProvider for TranscriptInputProvider {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        println!("{}", message);
        let mut lines = self.lines.lock().await;
        let input = lines
            .pop_front()
            .ok_or_else(|| RuntimeError::Input("No more inputs in transcript".to_string()))?;
        println!("> {}", input);
        Ok(input)
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Tui { log } => run_tui(log).await,
        Commands::Run { input, log } => run_headless(input, log).await,
    }
}

async fn run_tui(log_file: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let logger: Option<Arc<JsonLogger>> = log_file.map(|p| Arc::new(JsonLogger::new(p)));

    let result = run_tui_inner(logger.clone()).await;

    // Log any error before writing log file
    if let Err(ref e) = result {
        if let Some(ref logger) = logger {
            e.log_to(logger).await;
        }
    }

    // Write log file if configured
    if let Some(logger) = logger {
        if let Err(e) = logger.write().await {
            eprintln!("Failed to write log file: {}", e);
        }
    }

    result
}

async fn run_tui_inner(logger: Option<Arc<JsonLogger>>) -> Result<(), Box<dyn std::error::Error>> {
    let graph = build_example_graph();
    let graph_for_display = build_example_graph();

    let mut runtime = HadlRuntime::new(graph);
    let mut event_rx = runtime.subscribe();

    let (input_tx, input_rx) = mpsc::unbounded_channel::<String>();
    let (prompt_tx, mut prompt_rx) = mpsc::unbounded_channel::<String>();

    let input_provider = TuiInputProvider {
        input_rx: Arc::new(Mutex::new(input_rx)),
        prompt_tx,
    };

    let mut terminal = init_terminal()?;
    let mut dashboard = HadlDashboard::new();

    let client = Arc::new(copilot_sdk::Client::builder().use_stdio(true).build()?);
    client.start().await?;

    let client_for_runtime = Arc::clone(&client);
    let runtime_handle = tokio::spawn(async move {
        runtime
            .run(&input_provider, client_for_runtime.as_ref())
            .await
    });

    let result = run_tui_event_loop(
        &mut terminal,
        &mut dashboard,
        &graph_for_display,
        &mut event_rx,
        &mut prompt_rx,
        &input_tx,
        logger.clone(),
    )
    .await;

    restore_terminal()?;
    runtime_handle.abort();
    client.stop().await?;

    // Log runtime errors
    let runtime_result = runtime_handle.await;
    if let Ok(Err(ref e)) = runtime_result {
        if let Some(ref logger) = logger {
            e.log_to(logger).await;
        }
    }

    match runtime_result {
        Ok(Ok(res)) => println!("Runtime completed: {}", res),
        Ok(Err(e)) => eprintln!("Runtime error: {}", e),
        Err(e) if e.is_cancelled() => {}
        Err(e) => eprintln!("Task error: {}", e),
    }

    result
}

async fn run_headless(input_file: Option<PathBuf>, log_file: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let graph = build_example_graph();
    let mut runtime = HadlRuntime::new(graph);
    let mut event_rx = runtime.subscribe();

    let client = Arc::new(copilot_sdk::Client::builder().use_stdio(true).build()?);
    client.start().await?;

    let logger: Option<Arc<JsonLogger>> = log_file.map(|p| Arc::new(JsonLogger::new(p)));

    // Create appropriate input provider
    let result = if let Some(path) = input_file {
        let content = std::fs::read_to_string(&path)?;
        let lines: Vec<String> = content.lines().map(String::from).collect();
        let input_provider = TranscriptInputProvider::new(lines);

        // Spawn event handler
        let logger_clone = logger.clone();
        tokio::spawn(async move {
            let mut current_state: Option<usize> = None;
            while let Some(event) = event_rx.recv().await {
                print_event(&event);
                if let Some(ref logger) = logger_clone {
                    log_event(logger, &event, &mut current_state).await;
                }
            }
        });

        runtime.run(&input_provider, client.as_ref()).await
    } else {
        let input_provider = runtime::StdinInput;

        let logger_clone = logger.clone();
        tokio::spawn(async move {
            let mut current_state: Option<usize> = None;
            while let Some(event) = event_rx.recv().await {
                print_event(&event);
                if let Some(ref logger) = logger_clone {
                    log_event(logger, &event, &mut current_state).await;
                }
            }
        });

        runtime.run(&input_provider, client.as_ref()).await
    };

    client.stop().await?;

    // Log runtime errors before writing log file
    if let Err(ref e) = result {
        if let Some(ref logger) = logger {
            e.log_to(logger).await;
        }
    }

    // Write log file if configured
    if let Some(logger) = logger {
        if let Err(e) = logger.write().await {
            eprintln!("Failed to write log file: {}", e);
        }
    }

    match result {
        Ok(value) => {
            println!("\nCompleted: {}", value);
            Ok(())
        }
        Err(e) => {
            eprintln!("\nError: {}", e);
            Err(e.into())
        }
    }
}

fn print_event(event: &RuntimeEvent) {
    match event {
        RuntimeEvent::Started => println!("[Started]"),
        RuntimeEvent::NodeEntered(n) => println!("[Node {}]", n.index()),
        RuntimeEvent::ToolExecuting(desc) => println!("[Tool] {}", desc),
        RuntimeEvent::ToolComplete(result) => println!("[Result]\n{}", HadlJson::new(result.clone())),
        RuntimeEvent::Reasoning(content) => println!("[Thought] {}", content),
        RuntimeEvent::Error(msg) => eprintln!("[Error] {}", msg),
        _ => {}
    }
}

async fn log_event(logger: &JsonLogger, event: &RuntimeEvent, current_state: &mut Option<usize>) {
    match event {
        RuntimeEvent::NodeEntered(n) => {
            *current_state = Some(n.index());
        }
        RuntimeEvent::UserInput(value) => {
            logger.log_transition(*current_state, "user", &HadlJson::new(value.clone()).to_string()).await;
        }
        RuntimeEvent::Reasoning(content) => {
            logger.log_transition(*current_state, "thought", content).await;
        }
        RuntimeEvent::ReasoningDelta(_) => {
            // Skip deltas, only log complete reasoning blocks
        }
        RuntimeEvent::AssistantDelta(delta) => {
            logger.log_transition(*current_state, "agent", delta).await;
        }
        RuntimeEvent::ToolComplete(result) => {
            logger.log_transition(*current_state, "agent", &HadlJson::new(result.clone()).to_string()).await;
        }
        RuntimeEvent::Completed(result) => {
            logger.log_transition(*current_state, "agent", &format!("Completed:\n{}", HadlJson::new(result.clone()))).await;
        }
        RuntimeEvent::Error(msg) => {
            logger.log_error(*current_state, msg).await;
        }
        _ => {}
    }
}

fn build_example_graph() -> HadlGraph {
    let mut graph = HadlGraph::new();

    let s1 = graph.add_user(
        "What data schema are we building today?",
        json!({"type": "string"}),
    );
    let s2 = graph.add_tool(
        "Create a JSON schema for the user's data structure",
        json!({
            "type": "object",
            "properties": {
                "json_schema": {
                    "type": "string",
                    "description": "The generated JSON schema as a string"
                }
            },
            "required": ["json_schema"]
        }),
    );
    // Accept string feedback: "yes"/"ok" to confirm, anything else is feedback for retry
    let s3 = graph.add_user(
        "Does this look ok? (yes to confirm, or provide feedback)",
        json!({"type": "string"}),
    );

    graph.connect(s1, s2, Edge::Ok);
    graph.connect(s2, s3, Edge::Ok);
    graph.connect(s3, s2, Edge::Err);

    graph
}

async fn run_tui_event_loop(
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>,
    dashboard: &mut HadlDashboard,
    graph: &HadlGraph,
    event_rx: &mut mpsc::UnboundedReceiver<RuntimeEvent>,
    prompt_rx: &mut mpsc::UnboundedReceiver<String>,
    input_tx: &mpsc::UnboundedSender<String>,
    logger: Option<Arc<JsonLogger>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut waiting_for_input = false;
    let mut current_state: Option<usize> = None;

    loop {
        terminal.draw(|frame| {
            dashboard.draw(frame, graph);
        })?;

        while let Ok(event) = event_rx.try_recv() {
            if let Some(ref logger) = logger {
                log_event(logger, &event, &mut current_state).await;
            }
            dashboard.handle_event(event);
        }

        while let Ok(_prompt) = prompt_rx.try_recv() {
            waiting_for_input = true;
        }

        if crossterm_event::poll(Duration::from_millis(50))?
            && let CrosstermEvent::Key(key) = crossterm_event::read()?
            && key.kind == KeyEventKind::Press
        {
            match key.code {
                KeyCode::Char('q') if !waiting_for_input => {
                    return Ok(());
                }
                KeyCode::Char('c')
                    if key.modifiers.contains(crossterm::event::KeyModifiers::CONTROL) =>
                {
                    return Ok(());
                }
                KeyCode::Enter if waiting_for_input => {
                    let input = dashboard.take_input();
                    // Log user input
                    if let Some(ref logger) = logger {
                        logger.log_transition(current_state, "user", &input).await;
                    }
                    let _ = input_tx.send(input);
                    waiting_for_input = false;
                }
                KeyCode::Backspace if waiting_for_input => {
                    dashboard.pop_char();
                }
                KeyCode::Char(c) if waiting_for_input => {
                    dashboard.push_char(c);
                }
                KeyCode::Esc => {
                    return Ok(());
                }
                _ => {}
            }
        }

        if dashboard.is_completed() && !waiting_for_input {
            tokio::time::sleep(Duration::from_secs(2)).await;
            return Ok(());
        }
    }
}
