//! Runtime engine for executing HADL graphs.

use copilot_sdk::{Client, CopilotError, SessionConfig, SessionEventData, Tool, ToolResultObject};
use graph::{Edge, HadlGraph, State};
use jsonschema::JSONSchema;
use petgraph::graph::NodeIndex;
use serde_json::Value as JsonValue;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::mpsc;
use types::RuntimeEvent;

/// Errors that can occur during HADL runtime execution.
#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("Graph has no start node")]
    NoStartNode,
    #[error("Invalid node index")]
    InvalidNode,
    #[error("JSON schema validation failed: {0}")]
    SchemaValidation(String),
    #[error("Input error: {0}")]
    Input(String),
    #[error("Copilot SDK error: {0}")]
    CopilotSdk(#[from] CopilotError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

impl RuntimeError {
    /// Returns the state index where this error occurred, if known.
    pub fn state(&self) -> Option<usize> {
        None // Base errors don't have state context
    }
}

/// Wrapper that attaches state context to a RuntimeError.
#[derive(Debug, Error)]
#[error("{inner}")]
pub struct StatefulError {
    #[source]
    inner: RuntimeError,
    state: Option<usize>,
}

impl StatefulError {
    pub fn new(inner: RuntimeError, state: Option<usize>) -> Self {
        Self { inner, state }
    }

    pub fn state(&self) -> Option<usize> {
        self.state
    }

    pub fn inner(&self) -> &RuntimeError {
        &self.inner
    }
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
            .map_err(|e| RuntimeError::Input(e.to_string()))?;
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
    ) -> Result<JsonValue, StatefulError> {
        self.emit(RuntimeEvent::Started);

        let start = self.graph.start_node().ok_or_else(|| StatefulError::new(RuntimeError::NoStartNode, None))?;
        self.current_node = Some(start);
        self.emit(RuntimeEvent::NodeEntered(start));

        loop {
            let node = self.current_node.ok_or_else(|| StatefulError::new(RuntimeError::InvalidNode, None))?;
            let current_state = Some(node.index());
            let state = self
                .graph
                .get_state(node)
                .ok_or_else(|| StatefulError::new(RuntimeError::InvalidNode, current_state))?;

            let result = match state.clone() {
                State::User { prompt, schema } => {
                    self.execute_user_state(node, &prompt, &schema, input_provider)
                        .await
                }
                State::Tool { description, schema } => {
                    self.execute_tool_state(&description, &schema, client)
                        .await
                }
            };

            let (result, edge) = result.map_err(|e| StatefulError::new(e, current_state))?;

            if let JsonValue::Object(ref mut map) = self.context {
                map.insert(format!("node_{}", node.index()), result.clone());
            }

            if let Some(next) = self.graph.follow_edge(node, edge) {
                self.current_node = Some(next);
                self.emit(RuntimeEvent::NodeEntered(next));
            } else {
                self.emit(RuntimeEvent::Completed(result.clone()));
                return Ok(result);
            }
        }
    }

    async fn execute_user_state<I: InputProvider>(
        &self,
        node: NodeIndex,
        prompt: &str,
        schema: &JsonValue,
        input_provider: &I,
    ) -> Result<(JsonValue, Edge), RuntimeError> {
        self.emit(RuntimeEvent::UserPrompt(prompt.to_string()));

        let input = input_provider.prompt(prompt).await?;

        let value: JsonValue = serde_json::from_str(&input).unwrap_or_else(|_| {
            if schema.get("type") == Some(&JsonValue::String("string".to_string())) {
                JsonValue::String(input.clone())
            } else if schema.get("type") == Some(&JsonValue::String("boolean".to_string())) {
                match input.to_lowercase().as_str() {
                    "true" | "yes" | "y" | "1" => JsonValue::Bool(true),
                    "false" | "no" | "n" | "0" => JsonValue::Bool(false),
                    _ => JsonValue::String(input.clone()),
                }
            } else {
                JsonValue::String(input.clone())
            }
        });

        let compiled = JSONSchema::compile(schema)
            .map_err(|e| RuntimeError::SchemaValidation(e.to_string()))?;

        if compiled.is_valid(&value) {
            self.emit(RuntimeEvent::UserInput(value.clone()));
            
            // Check if this node has an Err edge (making it a choice/confirmation node)
            let has_err_edge = self.graph.follow_edge(node, Edge::Err).is_some();
            
            let edge = match &value {
                JsonValue::Bool(b) => {
                    if *b { Edge::Ok } else { Edge::Err }
                }
                JsonValue::String(s) if has_err_edge => {
                    // Only apply confirmation logic if this node has an Err edge
                    let lower = s.to_lowercase();
                    if lower == "yes" || lower == "ok" || lower == "y" || lower == "true" {
                        Edge::Ok
                    } else {
                        Edge::Err
                    }
                }
                _ => Edge::Ok,
            };
            Ok((value, edge))
        } else {
            self.emit(RuntimeEvent::Error(
                "Input does not match expected schema.".to_string(),
            ));
            Ok((value, Edge::Err))
        }
    }

    async fn execute_tool_state(
        &self,
        description: &str,
        schema: &JsonValue,
        client: &Client,
    ) -> Result<(JsonValue, Edge), RuntimeError> {
        self.emit(RuntimeEvent::ToolExecuting(description.to_string()));

        let tool = Tool::new("hadl_tool")
            .description(description)
            .schema(schema.clone());

        let config = SessionConfig {
            tools: vec![tool.clone()],
            ..Default::default()
        };

        let session = client.create_session(config).await?;

        let handler: copilot_sdk::ToolHandler = Arc::new(move |_name, args| {
            ToolResultObject::text(serde_json::to_string_pretty(&args).unwrap_or_default())
        });

        session
            .register_tool_with_handler(tool, Some(handler))
            .await;

        let mut events = session.subscribe();

        let context_str = serde_json::to_string_pretty(&self.context).unwrap_or_default();
        let schema_str = serde_json::to_string_pretty(schema).unwrap_or_default();
        let prompt = format!(
            "Context:\n{}\n\n\
             Task: {}\n\n\
             Use the 'hadl_tool' with arguments matching this schema:\n{}\n\n\
             Focus your reasoning on the task content, not the tool mechanics.",
            context_str, description, schema_str
        );

        session.send(prompt).await?;

        let mut tool_result: Option<JsonValue> = None;

        while let Ok(event) = events.recv().await {
            match &event.data {
                SessionEventData::AssistantReasoningDelta(reasoning) => {
                    self.emit(RuntimeEvent::ReasoningDelta(
                        reasoning.delta_content.clone(),
                    ));
                }
                SessionEventData::AssistantReasoning(reasoning) => {
                    self.emit(RuntimeEvent::Reasoning(reasoning.content.clone()));
                }
                SessionEventData::AssistantMessageDelta(delta) => {
                    self.emit(RuntimeEvent::AssistantDelta(delta.delta_content.clone()));
                }
                SessionEventData::ToolExecutionComplete(tool_data) => {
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
