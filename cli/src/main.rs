//! Pact CLI — command-line interface for running Pact programs.
//!
//! Loads .pact source files, parses them via pest, and runs them through
//! the AST interpreter with optional TUI dashboard.

use std::collections::HashMap;
use std::sync::Arc;

use clap::Parser as ClapParser;

use policy::{CedarValidator, PolicySpec};
use runtime::{CopilotClient, StdinComm, TranscriptComm, TuiComm, Interpreter, InterpreterContext};
use syntax::Pragma;
use types::RuntimeEvent;

// ---------------------------------------------------------------------------
// CLI definition
// ---------------------------------------------------------------------------

#[derive(ClapParser)]
#[command(name = "pact")]
#[command(about = "Pact - Lazy Validation and Self-Healing for Agentic Programs")]
struct Cli {
    /// Pact program file (.pact)
    program: std::path::PathBuf,

    /// Run with interactive TUI dashboard
    #[arg(long)]
    tui: bool,

    /// Path to Cedar policy file (JSON) — overrides @policy pragma
    #[arg(long)]
    policy: Option<std::path::PathBuf>,

    /// Connect to Copilot SDK for real gen/agent calls
    #[arg(long)]
    copilot: bool,

    /// Copilot model to use (e.g. gpt-4.1, claude-sonnet-4)
    #[arg(long)]
    model: Option<String>,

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
// Main
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    // Read and parse the Pact source file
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
        Some(validator)
    } else {
        None
    };

    // Parse workflow arguments
    let mut workflow_args = HashMap::new();
    for arg_str in &cli.args {
        let (name, value_str) = arg_str.split_once('=')
            .ok_or_else(|| format!("invalid --arg format '{}': expected name=value", arg_str))?;
        let value: serde_json::Value = serde_json::from_str(value_str)
            .unwrap_or_else(|_| serde_json::Value::String(value_str.to_string()));
        workflow_args.insert(name.to_string(), value);
    }

    if cli.tui {
        run_tui_mode(program, policy_validator, cli.copilot, cli.model.clone(), workflow_args, source).await
    } else {
        run_headless_mode(program, policy_validator, cli.copilot, cli.model.clone(), workflow_args, cli.input, cli.log).await
    }
}

// ---------------------------------------------------------------------------
// Headless execution (stdin or transcript)
// ---------------------------------------------------------------------------

async fn run_headless_mode(
    program: syntax::Program,
    policy_validator: Option<CedarValidator>,
    use_copilot: bool,
    model: Option<String>,
    args: HashMap<String, serde_json::Value>,
    input_file: Option<std::path::PathBuf>,
    log_file: Option<std::path::PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let copilot_client = if use_copilot {
        Some(Arc::new(CopilotClient::init_with_model(None, model).await?))
    } else {
        None
    };

    // Choose comm impl: transcript file or stdin
    if let Some(ref path) = input_file {
        let comm = Arc::new(TranscriptComm::from_file(path)
            .map_err(|e| format!("{e}"))?);
        let ctx = InterpreterContext {
            comm: comm.clone(),
            copilot_client: copilot_client.clone(),
        };
        let mut interp = Interpreter::new(ctx, policy_validator);
        let result = interp.run(&program, &args).await;

        // Write log if requested (always, even on error)
        if let Some(ref path) = log_file {
            drop(interp);
            let events = comm.take_events();
            write_event_log(path, &events)?;
        }

        match result {
            Ok(val) => println!("{}", serde_json::to_string_pretty(&val)?),
            Err(e) => { eprintln!("Error: {e}"); std::process::exit(1); }
        }
    } else {
        let comm = Arc::new(StdinComm);
        let ctx = InterpreterContext {
            comm,
            copilot_client: copilot_client.clone(),
        };
        let mut interp = Interpreter::new(ctx, policy_validator);
        let result = interp.run(&program, &args).await;
        match result {
            Ok(val) => println!("{}", serde_json::to_string_pretty(&val)?),
            Err(e) => { eprintln!("Error: {e}"); std::process::exit(1); }
        }
    }

    if let Some(client) = copilot_client {
        if let Ok(client) = Arc::try_unwrap(client) {
            client.shutdown().await;
        }
    }
    Ok(())
}

fn write_event_log(path: &std::path::Path, events: &[RuntimeEvent]) -> Result<(), Box<dyn std::error::Error>> {
    let entries: Vec<serde_json::Value> = events.iter().map(|e| match e {
        RuntimeEvent::Started => serde_json::json!({"type": "started"}),
        RuntimeEvent::WorkflowEntered(name) => serde_json::json!({"type": "workflow", "name": name}),
        RuntimeEvent::ExprStarted { start, end, description } => serde_json::json!({"type": "expr", "start": start, "end": end, "description": description}),
        RuntimeEvent::ExprEvaluating(desc) => serde_json::json!({"type": "eval", "description": desc}),
        RuntimeEvent::UserPrompt(prompt) => serde_json::json!({"type": "prompt", "message": prompt}),
        RuntimeEvent::UserInput(val) => serde_json::json!({"type": "input", "value": val.inner()}),
        RuntimeEvent::Say(msg) => serde_json::json!({"type": "say", "message": msg}),
        RuntimeEvent::GenExecuting(desc) => serde_json::json!({"type": "tool_start", "description": desc}),
        RuntimeEvent::GenComplete(val) => serde_json::json!({"type": "tool_done", "value": val.inner()}),
        RuntimeEvent::ReasoningDelta(delta) => serde_json::json!({"type": "reasoning_delta", "content": delta}),
        RuntimeEvent::Reasoning(text) => serde_json::json!({"type": "reasoning", "content": text}),
        RuntimeEvent::AssistantDelta(delta) => serde_json::json!({"type": "assistant_delta", "content": delta}),
        RuntimeEvent::Completed(val) => serde_json::json!({"type": "completed", "value": val.inner()}),
        RuntimeEvent::Error(err) => serde_json::json!({"type": "error", "message": err}),
        RuntimeEvent::PolicyInstalled(name) => serde_json::json!({"type": "policy_installed", "name": name}),
    }).collect();
    let json = serde_json::to_string_pretty(&entries)?;
    std::fs::write(path, json).map_err(|e| format!("failed to write log {}: {e}", path.display()))?;
    eprintln!("[log] Wrote {} events to {}", entries.len(), path.display());
    Ok(())
}

// ---------------------------------------------------------------------------
// TUI execution
// ---------------------------------------------------------------------------

async fn run_tui_mode(
    program: syntax::Program,
    policy_validator: Option<CedarValidator>,
    use_copilot: bool,
    model: Option<String>,
    args: HashMap<String, serde_json::Value>,
    source: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let (comm, event_rx, input_tx) = TuiComm::new();
    let comm = Arc::new(comm);

    let copilot_client = if use_copilot {
        // For streaming, copilot also needs to send events via the comm channel
        // We clone the sender from TuiComm's internal event_tx
        Some(Arc::new(CopilotClient::init_with_model(None, model).await?))
    } else {
        None
    };
    let copilot_for_shutdown = copilot_client.clone();

    let ctx = InterpreterContext {
        comm,
        copilot_client,
    };

    // Run TUI on a separate OS thread (synchronous terminal I/O)
    let tui_handle = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to create TUI runtime");
        rt.block_on(dashboard::run_tui(event_rx, input_tx, source))
    });

    // Run interpreter on main thread (AST types are !Send)
    let mut interp = Interpreter::new(ctx, policy_validator);
    let _ = interp.run(&program, &args).await;

    tui_handle.join()
        .map_err(|_| "TUI thread panicked")?
        .map_err(|e| format!("TUI error: {e}"))?;

    if let Some(client) = copilot_for_shutdown {
        if let Ok(client) = Arc::try_unwrap(client) {
            client.shutdown().await;
        }
    }
    Ok(())
}
