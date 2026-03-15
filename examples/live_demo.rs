//! Live demo: runs a HADL program with a real Copilot SDK connection.
//!
//! Usage: cargo run --example live_demo
//!
//! Requires `copilot` binary on PATH (install Copilot CLI).

use parser::hadl;
use runtime::{CopilotClient, Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    println!("Initializing Copilot SDK...");

    let client = match CopilotClient::init(None).await {
        Ok(c) => {
            println!("Connected to Copilot SDK.");
            Arc::new(c)
        }
        Err(e) => {
            eprintln!("Failed to connect to Copilot SDK: {e}");
            eprintln!();
            eprintln!("Troubleshooting:");
            eprintln!("  1. Is `copilot` on your PATH?  (which copilot)");
            eprintln!("  2. Are you authenticated?       (gh auth status)");
            eprintln!("  3. Can you run it manually?     (copilot --help)");
            std::process::exit(1);
        }
    };

    let program = hadl! {
        workflow live() -> String {
            let answer: Size = tool "What is 2 + 2? Reply with ONLY the number."
            user "The answer is: {answer}"
        }
    };

    let ctx = InterpreterContext {
        input_provider: Arc::new(StdinInput),
        copilot_client: Some(client.clone()),
        policy_validator: None,
        event_tx: None,
    };

    println!("Running HADL program...\n");
    match Interpreter::new(ctx).run(&program).await {
        Ok(result) => println!("\nResult: {result}"),
        Err(e) => eprintln!("\nRuntime error: {e}"),
    }

    // Graceful shutdown
    if let Ok(client) = Arc::try_unwrap(client) {
        client.shutdown().await;
    }
}
