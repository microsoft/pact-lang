//! Runtime engine for executing HADL graphs.

use copilot_sdk::{Client, SessionConfig, SessionEventData, Tool, ToolResultObject};
use graph::{Arg, Edge, EdgeKind, HadlGraph, SchemaType, State};
use petgraph::graph::NodeIndex;
use plugin::PluginManager;
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::mpsc;
use types::{RuntimeEvent, Value};

// Re-export RuntimeError for backward compatibility
pub use types::RuntimeError;

// Re-export plugin types for convenience
pub use plugin::{PluginManager as PluginMgr, StateTrait};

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
    /// Stores the output of each completed node (keyed by node index)
    node_outputs: HashMap<usize, Value>,
    event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
    plugin_manager: Option<Arc<PluginManager>>,
}

impl HadlRuntime {
    /// Creates a new runtime with the given graph.
    pub fn new(graph: HadlGraph) -> Self {
        Self {
            graph,
            current_node: None,
            node_outputs: HashMap::new(),
            event_tx: None,
            plugin_manager: None,
        }
    }

    /// Sets the plugin manager for executing plugin states.
    pub fn with_plugins(mut self, manager: PluginManager) -> Self {
        self.plugin_manager = Some(Arc::new(manager));
        self
    }

    /// Returns a reference to the plugin manager, if set.
    pub fn plugin_manager(&self) -> Option<&Arc<PluginManager>> {
        self.plugin_manager.as_ref()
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
    ) -> Result<Value, StatefulError> {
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

            // Collect inputs for this node from predecessor outputs
            let inputs = self.collect_inputs(node);

            let result = match state.clone() {
                State::User { prompt, inputs: input_args, output } => {
                    self.execute_user_state(node, &prompt, &input_args, &output, &inputs, input_provider)
                        .await
                }
                State::Tool { description, inputs: input_args, output } => {
                    self.execute_tool_state(&description, &input_args, &output, &inputs, client)
                        .await
                }
                State::Plugin { plugin_type, command, inputs: _input_args, output } => {
                    self.execute_plugin_state(&plugin_type, &command, &output, &inputs)
                        .await
                }
            };

            let (result, edge) = result.map_err(|e| StatefulError::new(e, current_state))?;

            // Store the output for this node
            self.node_outputs.insert(node.index(), result.clone());

            if let Some(next) = self.graph.follow_edge(node, edge.kind) {
                self.current_node = Some(next);
                self.emit(RuntimeEvent::NodeEntered(next));
            } else {
                self.emit(RuntimeEvent::Completed(result.clone()));
                return Ok(result);
            }
        }
    }

    /// Collect inputs for a node from its predecessor outputs.
    fn collect_inputs(&self, node: NodeIndex) -> HashMap<String, Value> {
        let mut inputs = HashMap::new();
        
        for (source, edge) in self.graph.incoming_edges(node) {
            if let Some(output) = self.node_outputs.get(&source.index()) {
                inputs.insert(edge.binding.clone(), output.clone());
            }
        }
        
        inputs
    }

    async fn execute_user_state<I: InputProvider>(
        &self,
        node: NodeIndex,
        prompt: &str,
        _input_args: &[Arg],
        output_schema: &SchemaType,
        _inputs: &HashMap<String, Value>,
        input_provider: &I,
    ) -> Result<(Value, Edge), RuntimeError> {
        self.emit(RuntimeEvent::UserPrompt(prompt.to_string()));

        let input = input_provider.prompt(prompt).await?;

        let json_value: JsonValue = serde_json::from_str(&input).unwrap_or_else(|_| {
            match output_schema {
                SchemaType::String { .. } => JsonValue::String(input.clone()),
                SchemaType::Boolean => {
                    match input.to_lowercase().as_str() {
                        "true" | "yes" | "y" | "1" => JsonValue::Bool(true),
                        "false" | "no" | "n" | "0" => JsonValue::Bool(false),
                        _ => JsonValue::String(input.clone()),
                    }
                }
                _ => JsonValue::String(input.clone()),
            }
        });

        let value = Value::new(json_value);

        match value.validate(output_schema) {
            Ok(()) => {
                self.emit(RuntimeEvent::UserInput(value.clone()));
                
                // Check if this node has an Err edge (making it a choice/confirmation node)
                let has_err_edge = self.graph.follow_edge(node, EdgeKind::Err).is_some();
                
                let edge = match value.inner() {
                    JsonValue::Bool(b) => {
                        if *b { 
                            Edge::ok("result") 
                        } else { 
                            Edge::err("error") 
                        }
                    }
                    JsonValue::String(s) if has_err_edge => {
                        // Only apply confirmation logic if this node has an Err edge
                        let lower = s.to_lowercase();
                        if lower == "yes" || lower == "ok" || lower == "y" || lower == "true" {
                            Edge::ok("result")
                        } else {
                            Edge::err("error")
                        }
                    }
                    _ => Edge::ok("result"),
                };
                Ok((value, edge))
            }
            Err(e) => {
                self.emit(RuntimeEvent::Error(e.to_string()));
                Ok((value, Edge::err("error")))
            }
        }
    }

    async fn execute_tool_state(
        &self,
        description: &str,
        _input_args: &[Arg],
        output_schema: &SchemaType,
        inputs: &HashMap<String, Value>,
        client: &Client,
    ) -> Result<(Value, Edge), RuntimeError> {
        self.emit(RuntimeEvent::ToolExecuting(description.to_string()));

        // Convert SchemaType to JSON for the Copilot SDK
        let schema_json: JsonValue = output_schema.clone().into();
        
        let tool = Tool::new("hadl_tool")
            .description(description)
            .schema(schema_json.clone());

        let config = SessionConfig {
            tools: vec![tool.clone()],
            ..Default::default()
        };

        let session = client.create_session(config).await
            .map_err(|e| RuntimeError::CopilotSdk(e.to_string()))?;

        let handler: copilot_sdk::ToolHandler = Arc::new(move |_name, args| {
            ToolResultObject::text(serde_json::to_string_pretty(&args).unwrap_or_default())
        });

        session
            .register_tool_with_handler(tool, Some(handler))
            .await;

        let mut events = session.subscribe();

        // Format inputs for the prompt
        let inputs_str = serde_json::to_string_pretty(
            &inputs.iter().map(|(k, v)| (k.clone(), v.inner().clone())).collect::<HashMap<_, _>>()
        ).unwrap_or_default();
        let schema_str = serde_json::to_string_pretty(&schema_json).unwrap_or_default();
        let prompt = format!(
            "Inputs from previous steps:\n{}\n\n\
             Your task: {}\n\n\
             You MUST call the 'hadl_tool' function with arguments that match this JSON schema:\n{}\n\n\
             The tool arguments should contain your complete response/output. Do not return empty objects.\n\
             Think step by step about what the output should contain, then call the tool with the full result.",
            inputs_str, description, schema_str
        );

        session.send(prompt).await
            .map_err(|e| RuntimeError::CopilotSdk(e.to_string()))?;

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
                    return Err(RuntimeError::CopilotSdk(err.message.clone()));
                }
                _ => {}
            }
        }

        let result = Value::new(tool_result.unwrap_or(JsonValue::Null));
        self.emit(RuntimeEvent::ToolComplete(result.clone()));
        Ok((result, Edge::ok("result")))
    }

    async fn execute_plugin_state(
        &self,
        plugin_type: &str,
        command: &str,
        output_schema: &SchemaType,
        inputs: &HashMap<String, Value>,
    ) -> Result<(Value, Edge), RuntimeError> {
        self.emit(RuntimeEvent::PluginExecuting(
            plugin_type.to_string(),
            command.to_string(),
        ));

        let plugin_manager = self
            .plugin_manager
            .as_ref()
            .ok_or_else(|| RuntimeError::PluginNotFound(plugin_type.to_string()))?;

        // Create channel for plugin events
        let (tx, mut rx) = mpsc::unbounded_channel::<RuntimeEvent>();

        // Spawn task to forward plugin events to the main event bus
        let event_tx = self.event_tx.clone();
        tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                if let Some(ref bus) = event_tx {
                    let _ = bus.send(event);
                }
            }
        });

        let result = plugin_manager
            .execute(plugin_type, command, inputs, output_schema, tx)
            .await?;

        self.emit(RuntimeEvent::PluginComplete(result.clone()));
        Ok((result, Edge::ok("result")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                .ok_or_else(|| RuntimeError::Input("No more responses".to_string()))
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
        let s1 = graph.add_user("Test prompt", vec![], SchemaType::string());
        let s2 = graph.add_tool(
            "Test tool",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::object(std::collections::HashMap::new()),
        );
        graph.connect(s1, s2, Edge::ok("input"));

        let runtime = HadlRuntime::new(graph);
        assert_eq!(runtime.graph().start_node(), Some(s1));
    }
}
