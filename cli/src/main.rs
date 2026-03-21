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
        if let Err(errors) = typecheck::check_program(&program) {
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
                // Resolve relative to the program file's directory
                let base = cli.program.parent().unwrap_or(std::path::Path::new("."));
                Some(base.join(&lit.value))
            }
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
        run_tui(program, policy_validator, cli.copilot, workflow_args).await
    } else {
        run_headless(program, policy_validator, cli.copilot, workflow_args).await
    }
}

async fn run_headless(
    program: syntax::Program,
    policy_validator: Option<Arc<CedarValidator>>,
    use_copilot: bool,
    args: HashMap<String, serde_json::Value>,
) -> Result<(), Box<dyn std::error::Error>> {
    let copilot_client = if use_copilot {
        Some(Arc::new(CopilotClient::init(None).await
            .map_err(|e| e.diagnostic())?))
    } else {
        None
    };

    let ctx = InterpreterContext {
        input_provider: Arc::new(runtime::StdinInput),
        copilot_client: copilot_client.clone(),
        policy_validator,
        event_tx: None,
    };
    let mut interp = Interpreter::new(ctx);
    let result = interp.run(&program, &args).await?;
    println!("{}", serde_json::to_string_pretty(&result)?);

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
) -> Result<(), Box<dyn std::error::Error>> {
    let (event_tx, event_rx) = mpsc::unbounded_channel::<RuntimeEvent>();
    let (input_tx, input_rx) = mpsc::unbounded_channel::<String>();
    let (prompt_tx, mut prompt_rx) = mpsc::unbounded_channel::<String>();

    let copilot_client = if use_copilot {
        Some(Arc::new(CopilotClient::init_with_streaming(Some(event_tx.clone()), true).await
            .map_err(|e| e.diagnostic())?))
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
        rt.block_on(dashboard::run_tui(event_rx, input_tx))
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
