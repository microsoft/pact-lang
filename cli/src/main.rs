//! HADL CLI — command-line interface for running HADL programs.
//!
//! Loads .hadl source files, parses them via pest, and runs them through
//! the AST interpreter with optional TUI dashboard.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use clap::Parser as ClapParser;
use tokio::sync::mpsc;

use policy::{CedarValidator, PolicySpec};
use runtime::{CopilotClient, InputProvider, Interpreter, InterpreterContext};
use syntax::Pragma;
use types::{RuntimeError, RuntimeEvent};

// ---------------------------------------------------------------------------
// CLI definition
// ---------------------------------------------------------------------------

#[derive(ClapParser)]
#[command(name = "hadl")]
#[command(about = "HADL - Hierarchical Agent Dataflow Language")]
struct Cli {
    /// HADL program file (.hadl)
    program: std::path::PathBuf,

    /// Run with interactive TUI dashboard
    #[arg(long)]
    tui: bool,

    /// Path to Cedar policy file (JSON) — overrides @policy pragma
    #[arg(long)]
    policy: Option<std::path::PathBuf>,

    /// Connect to Copilot SDK for real tool/agent calls
    #[arg(long)]
    copilot: bool,

    /// Skip type checking (run program without type validation)
    #[arg(long)]
    no_typecheck: bool,

    /// Workflow argument as name=value (repeatable, values parsed as JSON)
    #[arg(long = "arg", value_name = "NAME=VALUE")]
    args: Vec<String>,

    /// Input transcript file (newline-separated user inputs)
    #[arg(short, long)]
    input: Option<std::path::PathBuf>,

    /// Output log file (JSON array of runtime events)
    #[arg(short, long)]
    log: Option<std::path::PathBuf>,
}

// ---------------------------------------------------------------------------
// TUI input provider (sends prompts to dashboard, receives input back)
// ---------------------------------------------------------------------------

struct TuiInput {
    prompt_tx: mpsc::UnboundedSender<String>,
    input_rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<String>>,
}

#[async_trait]
impl InputProvider for TuiInput {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        self.prompt_tx.send(message.to_string())
            .map_err(|e| RuntimeError::Input(e.to_string()))?;
        self.input_rx.lock().await.recv().await
            .ok_or_else(|| RuntimeError::Input("TUI input channel closed".into()))
    }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    // Read and parse the HADL source file
    let source = std::fs::read_to_string(&cli.program)
        .map_err(|e| format!("failed to read {}: {e}", cli.program.display()))?;
    let program = syntax::parse_program(&source)
        .map_err(|e| format!("parse error: {e}"))?;

    // Type-check the program (unless --no-typecheck is set)
    if !cli.no_typecheck {
        if let Err(errors) = syntax::check_program(&program) {
            for err in &errors {
                eprintln!("type error: {err}");
            }
            return Err(format!("{} type error(s) found", errors.len()).into());
        }
    }

    // Load policy: CLI flag takes precedence over @policy pragma
    let policy_path = cli.policy.clone().or_else(|| {
        program.pragmas.iter().find_map(|p| match p {
            Pragma::Policy(lit) => {
                let base = cli.program.parent().unwrap_or(std::path::Path::new("."));
                Some(base.join(&lit.value))
            }
            _ => None,
        })
    });

    let policy_validator = if let Some(policy_path) = &policy_path {
        let policy_json = std::fs::read_to_string(policy_path)
            .map_err(|e| format!("failed to read policy {}: {e}", policy_path.display()))?;
        let spec: PolicySpec = serde_json::from_str(&policy_json)
            .map_err(|e| format!("invalid policy JSON: {e}"))?;
        let validator = CedarValidator::new(spec)
            .map_err(|e| format!("invalid policy: {e}"))?;
        Some(Arc::new(validator))
    } else {
        None
    };

    // Parse workflow arguments from --arg flags
    let mut workflow_args = HashMap::new();
    for arg_str in &cli.args {
        let (name, value_str) = arg_str.split_once('=')
            .ok_or_else(|| format!("invalid --arg format '{}': expected name=value", arg_str))?;
        let value: serde_json::Value = serde_json::from_str(value_str)
            .unwrap_or_else(|_| serde_json::Value::String(value_str.to_string()));
        workflow_args.insert(name.to_string(), value);
    }

    if cli.tui {
        run_tui(program, policy_validator, cli.copilot, workflow_args, source).await
    } else {
        run_headless(program, policy_validator, cli.copilot, workflow_args, cli.input, cli.log).await
    }
}

// ---------------------------------------------------------------------------
// Transcript input provider
// ---------------------------------------------------------------------------

/// Input provider that reads from a pre-recorded transcript file.
/// Returns lines in order. On EOF, returns an error (program terminates).
struct TranscriptInput {
    lines: std::sync::Mutex<Vec<String>>,
}

impl TranscriptInput {
    fn from_file(path: &std::path::Path) -> Result<Self, Box<dyn std::error::Error>> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read transcript {}: {e}", path.display()))?;
        let mut lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();
        lines.reverse(); // pop from the end
        Ok(Self { lines: std::sync::Mutex::new(lines) })
    }
}

#[async_trait]
impl InputProvider for TranscriptInput {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        let mut lines = self.lines.lock().unwrap();
        match lines.pop() {
            Some(line) => {
                eprintln!("[transcript] {message} > {line}");
                Ok(line)
            }
            None => Err(RuntimeError::Input("transcript EOF".to_string())),
        }
    }
}

// ---------------------------------------------------------------------------
// Headless execution
// ---------------------------------------------------------------------------

async fn run_headless(
    program: syntax::Program,
    policy_validator: Option<Arc<CedarValidator>>,
    use_copilot: bool,
    args: HashMap<String, serde_json::Value>,
    input_file: Option<std::path::PathBuf>,
    log_file: Option<std::path::PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let copilot_client = if use_copilot {
        Some(Arc::new(CopilotClient::init(None).await?))
    } else {
        None
    };

    // Set up event logging channel if --log is specified
    let (event_tx, event_rx) = if log_file.is_some() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<RuntimeEvent>();
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };

    // Choose input provider: transcript file or stdin
    if let Some(ref path) = input_file {
        let input = TranscriptInput::from_file(path)?;
        let ctx = InterpreterContext {
            input_provider: Arc::new(input),
            copilot_client: copilot_client.clone(),
            policy_validator,
            event_tx,
        };
        run_with_ctx(ctx, program, args, log_file, copilot_client, event_rx).await
    } else {
        let ctx = InterpreterContext {
            input_provider: Arc::new(runtime::StdinInput),
            copilot_client: copilot_client.clone(),
            policy_validator,
            event_tx,
        };
        run_with_ctx(ctx, program, args, log_file, copilot_client, event_rx).await
    }
}

async fn run_with_ctx<I: InputProvider>(
    ctx: InterpreterContext<I>,
    program: syntax::Program,
    args: HashMap<String, serde_json::Value>,
    log_file: Option<std::path::PathBuf>,
    copilot_client: Option<Arc<CopilotClient>>,
    event_rx: Option<tokio::sync::mpsc::UnboundedReceiver<RuntimeEvent>>,
) -> Result<(), Box<dyn std::error::Error>> {

    // Collect events in background if logging
    let log_handle = if let Some(mut rx) = event_rx {
        Some(tokio::spawn(async move {
            let mut events = Vec::new();
            while let Some(evt) = rx.recv().await {
                events.push(evt);
            }
            events
        }))
    } else {
        None
    };

    let mut interp = Interpreter::new(ctx);
    let result = interp.run(&program, &args).await;

    // Write log file (always, even on error — ensures transcript output is captured)
    if let Some(ref path) = log_file {
        // Drop the interpreter to close the event channel
        drop(interp);
        if let Some(handle) = log_handle {
            let events = handle.await.unwrap_or_default();
            let log_entries: Vec<serde_json::Value> = events.iter().map(|e| {
                match e {
                    RuntimeEvent::Started => serde_json::json!({"type": "started"}),
                    RuntimeEvent::WorkflowEntered(name) => serde_json::json!({"type": "workflow", "name": name}),
                    RuntimeEvent::ExprStarted { start, end, description } => serde_json::json!({"type": "expr", "start": start, "end": end, "description": description}),
                    RuntimeEvent::ExprEvaluating(desc) => serde_json::json!({"type": "eval", "description": desc}),
                    RuntimeEvent::UserPrompt(prompt) => serde_json::json!({"type": "prompt", "message": prompt}),
                    RuntimeEvent::UserInput(val) => serde_json::json!({"type": "input", "value": val.inner()}),
                    RuntimeEvent::ToolExecuting(desc) => serde_json::json!({"type": "tool_start", "description": desc}),
                    RuntimeEvent::ToolComplete(val) => serde_json::json!({"type": "tool_done", "value": val.inner()}),
                    RuntimeEvent::ReasoningDelta(delta) => serde_json::json!({"type": "reasoning_delta", "content": delta}),
                    RuntimeEvent::Reasoning(text) => serde_json::json!({"type": "reasoning", "content": text}),
                    RuntimeEvent::AssistantDelta(delta) => serde_json::json!({"type": "assistant_delta", "content": delta}),
                    RuntimeEvent::Completed(val) => serde_json::json!({"type": "completed", "value": val.inner()}),
                    RuntimeEvent::Error(err) => serde_json::json!({"type": "error", "message": err}),
                }
            }).collect();
            let log_json = serde_json::to_string_pretty(&log_entries)?;
            std::fs::write(path, log_json)
                .map_err(|e| format!("failed to write log {}: {e}", path.display()))?;
            eprintln!("[log] Wrote {} events to {}", log_entries.len(), path.display());
        }
    }

    match result {
        Ok(val) => {
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
    }

    // Graceful shutdown
    if let Some(client) = copilot_client {
        if let Ok(client) = Arc::try_unwrap(client) {
            client.shutdown().await;
        }
    }
    Ok(())
}

async fn run_tui(
    program: syntax::Program,
    policy_validator: Option<Arc<CedarValidator>>,
    use_copilot: bool,
    args: HashMap<String, serde_json::Value>,
    source: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let (event_tx, event_rx) = mpsc::unbounded_channel::<RuntimeEvent>();
    let (input_tx, input_rx) = mpsc::unbounded_channel::<String>();
    let (prompt_tx, mut prompt_rx) = mpsc::unbounded_channel::<String>();

    let copilot_client = if use_copilot {
        Some(Arc::new(CopilotClient::init_with_streaming(Some(event_tx.clone()), true).await?))
    } else {
        None
    };

    let copilot_client_for_shutdown = copilot_client.clone();

    let tui_input = Arc::new(TuiInput {
        prompt_tx,
        input_rx: tokio::sync::Mutex::new(input_rx),
    });

    let ctx = InterpreterContext {
        input_provider: tui_input,
        copilot_client,
        policy_validator,
        event_tx: Some(event_tx.clone()),
    };

    // Forward prompt events to the dashboard's event channel
    let event_tx_clone = event_tx.clone();
    tokio::spawn(async move {
        while let Some(prompt) = prompt_rx.recv().await {
            let _ = event_tx_clone.send(RuntimeEvent::UserPrompt(prompt));
        }
    });

    // Run TUI on a separate OS thread (it does synchronous terminal I/O)
    let tui_handle = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to create TUI runtime");
        rt.block_on(dashboard::run_tui(event_rx, input_tx, source))
    });

    // Run interpreter on main thread (AST types are !Send)
    let mut interp = Interpreter::new(ctx);
    match interp.run(&program, &args).await {
        Ok(_) => {}
        Err(e) => {
            let _ = event_tx.send(RuntimeEvent::Error(e.to_string()));
        }
    }

    // Wait for TUI thread to finish (user presses 'q')
    tui_handle.join()
        .map_err(|_| "TUI thread panicked")?
        .map_err(|e| format!("TUI error: {e}"))?;

    // Graceful shutdown
    if let Some(client) = copilot_client_for_shutdown {
        if let Ok(client) = Arc::try_unwrap(client) {
            client.shutdown().await;
        }
    }

    Ok(())
}
