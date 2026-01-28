use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use hadl::{
    init_terminal, restore_terminal, Edge, HadlDashboard, HadlGraph, HadlRuntime,
    InputProvider, RuntimeError, RuntimeEvent,
};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Mutex};

/// TUI-based input provider that uses channels for async input.
struct TuiInputProvider {
    input_rx: Arc<Mutex<mpsc::UnboundedReceiver<String>>>,
    prompt_tx: mpsc::UnboundedSender<String>,
}

#[async_trait::async_trait]
impl InputProvider for TuiInputProvider {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        // Signal that we need input
        let _ = self.prompt_tx.send(message.to_string());
        // Wait for input from TUI
        let mut rx = self.input_rx.lock().await;
        rx.recv()
            .await
            .ok_or_else(|| RuntimeError::SchemaValidation("Input channel closed".to_string()))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Build example graph
    let graph = build_example_graph();

    // Clone graph for dashboard rendering
    let graph_for_display = build_example_graph();

    // Create runtime and subscribe to events
    let mut runtime = HadlRuntime::new(graph);
    let mut event_rx = runtime.subscribe();

    // Channels for TUI input
    let (input_tx, input_rx) = mpsc::unbounded_channel::<String>();
    let (prompt_tx, mut prompt_rx) = mpsc::unbounded_channel::<String>();

    let input_provider = TuiInputProvider {
        input_rx: Arc::new(Mutex::new(input_rx)),
        prompt_tx,
    };

    // Initialize terminal
    let mut terminal = init_terminal()?;
    let mut dashboard = HadlDashboard::new();

    // Create Copilot client
    let client = Arc::new(copilot_sdk::Client::builder().use_stdio(true).build()?);
    client.start().await?;

    // Spawn runtime task
    let client_for_runtime = Arc::clone(&client);
    let runtime_handle = tokio::spawn(async move {
        runtime.run(&input_provider, client_for_runtime.as_ref()).await
    });

    // Main event loop
    let result = run_event_loop(
        &mut terminal,
        &mut dashboard,
        &graph_for_display,
        &mut event_rx,
        &mut prompt_rx,
        &input_tx,
    )
    .await;

    // Cleanup
    restore_terminal()?;
    
    // Abort the runtime task if still running (user pressed ESC/q)
    runtime_handle.abort();
    
    client.stop().await?;

    // Check runtime result (will be Err if aborted)
    match runtime_handle.await {
        Ok(Ok(result)) => println!("Runtime completed: {}", result),
        Ok(Err(e)) => eprintln!("Runtime error: {}", e),
        Err(e) if e.is_cancelled() => {} // User quit early, no message needed
        Err(e) => eprintln!("Task error: {}", e),
    }

    result
}

fn build_example_graph() -> HadlGraph {
    let mut graph = HadlGraph::new();

    let s1 = graph.add_user(
        "What data schema are we building today?",
        json!({"type": "string"}),
    );
    let s2 = graph.add_tool(
        "Create a schema for the user's prompt",
        json!({"type": "string"}),
    );
    let s3 = graph.add_user(
        "Does this look ok?",
        json!({"type": "boolean"}),
    );

    graph.connect(s1, s2, Edge::Ok);
    graph.connect(s2, s3, Edge::Ok);
    graph.connect(s3, s2, Edge::Err);

    graph
}

async fn run_event_loop(
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>,
    dashboard: &mut HadlDashboard,
    graph: &HadlGraph,
    event_rx: &mut mpsc::UnboundedReceiver<RuntimeEvent>,
    prompt_rx: &mut mpsc::UnboundedReceiver<String>,
    input_tx: &mpsc::UnboundedSender<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut waiting_for_input = false;

    loop {
        // Draw UI
        terminal.draw(|frame| {
            dashboard.draw(frame, graph);
        })?;

        // Check for runtime events (non-blocking)
        while let Ok(event) = event_rx.try_recv() {
            dashboard.handle_event(event);
        }

        // Check for prompt requests (non-blocking)
        while let Ok(_prompt) = prompt_rx.try_recv() {
            waiting_for_input = true;
        }

        // Handle keyboard input
        if event::poll(Duration::from_millis(50))?
            && let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press {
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

        // Check if completed
        if dashboard.is_completed() && !waiting_for_input {
            // Wait a moment for user to see completion
            tokio::time::sleep(Duration::from_secs(2)).await;
            return Ok(());
        }
    }
}
