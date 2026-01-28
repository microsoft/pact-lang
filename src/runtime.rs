//! Runtime engine for executing HADL graphs.

use crate::graph::{Edge, HadlGraph, State};
use copilot_sdk::{Client, CopilotError, SessionConfig, SessionEventData, Tool, ToolResultObject};
use jsonschema::JSONSchema;
use petgraph::graph::NodeIndex;
use serde_json::Value as JsonValue;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::mpsc;

/// Errors that can occur during HADL runtime execution.
#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("Graph has no start node")]
    NoStartNode,
    #[error("Invalid node index")]
    InvalidNode,
    #[error("JSON schema validation failed: {0}")]
    SchemaValidation(String),
    #[error("Copilot SDK error: {0}")]
    CopilotSdk(#[from] CopilotError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Events emitted during runtime execution for the dashboard.
#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    /// Runtime started execution.
    Started,
    /// Moved to a new node.
    NodeEntered(NodeIndex),
    /// Waiting for user input with the given prompt.
    UserPrompt(String),
    /// User provided input.
    UserInput(JsonValue),
    /// Tool is being executed.
    ToolExecuting(String),
    /// Tool execution completed.
    ToolComplete(JsonValue),
    /// Reasoning/thinking text from Copilot (streaming delta).
    ReasoningDelta(String),
    /// Complete reasoning block.
    Reasoning(String),
    /// Assistant message delta (streaming).
    AssistantDelta(String),
    /// Execution completed successfully.
    Completed(JsonValue),
    /// Execution encountered an error.
    Error(String),
}

/// Input provider trait for user interactions.
#[async_trait::async_trait]
pub trait InputProvider: Send + Sync {
    /// Prompts the user and returns their input as a string.
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError>;
}

/// Simple stdin input provider for CLI usage.
pub struct StdinInput;

#[async_trait::async_trait]
impl InputProvider for StdinInput {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        println!("{}", message);
        let mut input = String::new();
        std::io::stdin()
            .read_line(&mut input)
            .map_err(|e| RuntimeError::SchemaValidation(e.to_string()))?;
        Ok(input.trim().to_string())
    }
}

/// The HADL runtime executes graph-based agentic programs.
pub struct HadlRuntime {
    graph: HadlGraph,
    current_node: Option<NodeIndex>,
    context: JsonValue,
    event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
}

impl HadlRuntime {
    /// Creates a new runtime with the given graph.
    pub fn new(graph: HadlGraph) -> Self {
        Self {
            graph,
            current_node: None,
            context: JsonValue::Object(serde_json::Map::new()),
            event_tx: None,
        }
    }

    /// Returns a reference to the graph.
    pub fn graph(&self) -> &HadlGraph {
        &self.graph
    }

    /// Returns the current node being executed.
    pub fn current_node(&self) -> Option<NodeIndex> {
        self.current_node
    }

    /// Subscribe to runtime events.
    pub fn subscribe(&mut self) -> mpsc::UnboundedReceiver<RuntimeEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.event_tx = Some(tx);
        rx
    }

    /// Emit an event to subscribers.
    fn emit(&self, event: RuntimeEvent) {
        if let Some(tx) = &self.event_tx {
            let _ = tx.send(event);
        }
    }

    /// Run the graph to completion with the given input provider.
    pub async fn run<I: InputProvider>(
        &mut self,
        input_provider: &I,
        client: &Client,
    ) -> Result<JsonValue, RuntimeError> {
        self.emit(RuntimeEvent::Started);

        // Find start node
        let start = self.graph.start_node().ok_or(RuntimeError::NoStartNode)?;
        self.current_node = Some(start);
        self.emit(RuntimeEvent::NodeEntered(start));

        loop {
            let node = self.current_node.ok_or(RuntimeError::InvalidNode)?;
            let state = self.graph.get_state(node).ok_or(RuntimeError::InvalidNode)?;

            let (result, edge) = match state.clone() {
                State::User { prompt, schema } => {
                    self.execute_user_state(&prompt, &schema, input_provider).await?
                }
                State::Tool { description, schema } => {
                    self.execute_tool_state(&description, &schema, client).await?
                }
            };

            // Store result in context
            if let JsonValue::Object(ref mut map) = self.context {
                map.insert(format!("node_{}", node.index()), result.clone());
            }

            // Check if this is an end node (no outgoing edge of the type we need)
            if let Some(next) = self.graph.follow_edge(node, edge) {
                self.current_node = Some(next);
                self.emit(RuntimeEvent::NodeEntered(next));
            } else {
                // No edge to follow - we're done
                self.emit(RuntimeEvent::Completed(result.clone()));
                return Ok(result);
            }
        }
    }

    /// Execute a User state: prompt once, validate, return Ok/Err edge.
    async fn execute_user_state<I: InputProvider>(
        &self,
        prompt: &str,
        schema: &JsonValue,
        input_provider: &I,
    ) -> Result<(JsonValue, Edge), RuntimeError> {
        self.emit(RuntimeEvent::UserPrompt(prompt.to_string()));

        let input = input_provider.prompt(prompt).await?;

        // Parse input as JSON, or wrap string
        let value: JsonValue = serde_json::from_str(&input).unwrap_or_else(|_| {
            // If schema expects a string, wrap the input
            if schema.get("type") == Some(&JsonValue::String("string".to_string())) {
                JsonValue::String(input.clone())
            } else if schema.get("type") == Some(&JsonValue::String("boolean".to_string())) {
                // Handle boolean parsing
                match input.to_lowercase().as_str() {
                    "true" | "yes" | "y" | "1" => JsonValue::Bool(true),
                    "false" | "no" | "n" | "0" => JsonValue::Bool(false),
                    _ => JsonValue::String(input.clone()),
                }
            } else {
                JsonValue::String(input.clone())
            }
        });

        // Validate against schema
        let compiled = JSONSchema::compile(schema)
            .map_err(|e| RuntimeError::SchemaValidation(e.to_string()))?;

        if compiled.is_valid(&value) {
            self.emit(RuntimeEvent::UserInput(value.clone()));
            // For boolean, determine edge based on value
            let edge = if let JsonValue::Bool(b) = &value {
                if *b { Edge::Ok } else { Edge::Err }
            } else {
                Edge::Ok
            };
            Ok((value, edge))
        } else {
            self.emit(RuntimeEvent::Error(
                "Input does not match expected schema.".to_string(),
            ));
            Ok((value, Edge::Err))
        }
    }

    /// Execute a Tool state: invoke Copilot SDK with tool definition.
    async fn execute_tool_state(
        &self,
        description: &str,
        schema: &JsonValue,
        client: &Client,
    ) -> Result<(JsonValue, Edge), RuntimeError> {
        self.emit(RuntimeEvent::ToolExecuting(description.to_string()));

        // Create tool definition
        let tool = Tool::new("hadl_tool")
            .description(description)
            .schema(schema.clone());

        // Create session with tool
        let config = SessionConfig {
            tools: vec![tool.clone()],
            ..Default::default()
        };

        let session = client.create_session(config).await?;

        // Register a handler that returns the tool arguments as the result
        let _result_schema = schema.clone();
        let handler: copilot_sdk::ToolHandler = Arc::new(move |_name, args| {
            ToolResultObject::text(serde_json::to_string_pretty(&args).unwrap_or_default())
        });

        session
            .register_tool_with_handler(tool, Some(handler))
            .await;

        // Subscribe to events
        let mut events = session.subscribe();

        // Build prompt from context
        let context_str = serde_json::to_string_pretty(&self.context).unwrap_or_default();
        let prompt = format!(
            "Based on this context:\n{}\n\nPlease execute the tool to: {}",
            context_str, description
        );

        session.send(prompt).await?;

        // Collect result
        let mut tool_result: Option<JsonValue> = None;

        while let Ok(event) = events.recv().await {
            match &event.data {
                SessionEventData::AssistantReasoningDelta(reasoning) => {
                    self.emit(RuntimeEvent::ReasoningDelta(reasoning.delta_content.clone()));
                }
                SessionEventData::AssistantReasoning(reasoning) => {
                    self.emit(RuntimeEvent::Reasoning(reasoning.content.clone()));
                }
                SessionEventData::AssistantMessageDelta(delta) => {
                    self.emit(RuntimeEvent::AssistantDelta(delta.delta_content.clone()));
                }
                SessionEventData::ToolExecutionComplete(tool_data) => {
                    // Parse tool result - result is Option<ToolResultContent> with content: String
                    if let Some(result_content) = &tool_data.result {
                        let result_str = &result_content.content;
                        if let Ok(parsed) = serde_json::from_str::<JsonValue>(result_str) {
                            tool_result = Some(parsed);
                        } else {
                            tool_result = Some(JsonValue::String(result_str.clone()));
                        }
                    }
                }
                SessionEventData::SessionIdle(_) => break,
                SessionEventData::SessionError(err) => {
                    self.emit(RuntimeEvent::Error(err.message.clone()));
                    return Err(RuntimeError::SchemaValidation(err.message.clone()));
                }
                _ => {}
            }
        }

        let result = tool_result.unwrap_or(JsonValue::Null);
        self.emit(RuntimeEvent::ToolComplete(result.clone()));
        Ok((result, Edge::Ok))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[allow(dead_code)]
    struct MockInput {
        responses: std::sync::Mutex<Vec<String>>,
    }

    #[allow(dead_code)]
    impl MockInput {
        fn new(responses: Vec<&str>) -> Self {
            Self {
                responses: std::sync::Mutex::new(
                    responses.into_iter().map(String::from).rev().collect(),
                ),
            }
        }
    }

    #[async_trait::async_trait]
    impl InputProvider for MockInput {
        async fn prompt(&self, _message: &str) -> Result<String, RuntimeError> {
            self.responses
                .lock()
                .unwrap()
                .pop()
                .ok_or_else(|| RuntimeError::SchemaValidation("No more responses".to_string()))
        }
    }

    #[test]
    fn test_runtime_creation() {
        let graph = HadlGraph::new();
        let runtime = HadlRuntime::new(graph);
        assert!(runtime.current_node().is_none());
    }

    #[test]
    fn test_start_node_detection() {
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Test prompt", json!({"type": "string"}));
        let s2 = graph.add_tool("Test tool", json!({"type": "object"}));
        graph.connect(s1, s2, Edge::Ok);

        let runtime = HadlRuntime::new(graph);
        assert_eq!(runtime.graph().start_node(), Some(s1));
    }
}
