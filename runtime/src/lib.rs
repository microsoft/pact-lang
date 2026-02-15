//! Runtime engine for executing HADL graphs.

use copilot_sdk::{
    Client, PermissionRequest, PermissionRequestResult, SessionConfig, SessionEventData, Tool,
    ToolResultObject,
};
use graph::{Arg, Edge, EdgeKind, HadlGraph, SchemaType, State};
use petgraph::graph::NodeIndex;
use plugin::PluginManager;
use policy::{
    AuthTriplet, Action as PolicyAction, CedarValidator, DataLineage, EnforcementMode,
    FileAccessType, Principal as PolicyPrincipal, Resource as PolicyResource,
};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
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
    /// Optional Cedar policy validator for runtime authorization checks.
    cedar_validator: Option<Arc<CedarValidator>>,
    /// Data lineage tracked during execution for provenance-based policy checks.
    data_lineage: Option<Arc<RwLock<DataLineage>>>,
    /// Policy enforcement mode (Strict, Audit, or Disabled).
    enforcement_mode: EnforcementMode,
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
            cedar_validator: None,
            data_lineage: None,
            enforcement_mode: EnforcementMode::Strict,
        }
    }

    /// Sets the plugin manager for executing plugin states.
    pub fn with_plugins(mut self, manager: PluginManager) -> Self {
        self.plugin_manager = Some(Arc::new(manager));
        self
    }

    /// Sets the Cedar policy validator and data lineage for runtime authorization.
    ///
    /// When set, every tool call by the AI agent will be checked against
    /// Cedar policies before execution. If a policy forbids the action,
    /// the tool call is blocked.
    pub fn with_policy(
        mut self,
        validator: CedarValidator,
        lineage: DataLineage,
        enforcement: EnforcementMode,
    ) -> Self {
        self.cedar_validator = Some(Arc::new(validator));
        self.data_lineage = Some(Arc::new(RwLock::new(lineage)));
        self.enforcement_mode = enforcement;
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
                State::Tool { description, policies, inputs: input_args, output } => {
                    self.execute_tool_state(&description, &policies, &input_args, &output, &inputs, client)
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

            // Update data lineage: compute provenance from predecessor nodes
            if let Some(ref lineage) = self.data_lineage {
                let predecessor_ids: Vec<usize> = self
                    .graph
                    .incoming_edges(node)
                    .iter()
                    .map(|(source, _)| source.index())
                    .collect();
                let mut lineage = lineage.write().unwrap();
                lineage.compute_node_provenance(node.index(), &predecessor_ids);

                // For plugin states, add file provenance from the command
                if let Some(State::Plugin { command, .. }) =
                    self.graph.get_state(node).cloned()
                {
                    if let Some(file_path) = extract_file_path_from_command(&command) {
                        if let Some(prov) =
                            lineage.get_node_provenance(node.index()).cloned()
                        {
                            let mut updated = prov;
                            updated.source_files.insert(file_path);
                            lineage.set_node_provenance(node.index(), updated);
                        }
                    }
                }
            }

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
        node_policies: &[String],
        _input_args: &[Arg],
        output_schema: &SchemaType,
        inputs: &HashMap<String, Value>,
        client: &Client,
    ) -> Result<(Value, Edge), RuntimeError> {
        self.emit(RuntimeEvent::ToolExecuting(description.to_string()));

        // Resolve the active validator based on the node's `policies` array:
        //   []        → no policies enforced (None)
        //   ["*"]     → all policies (full validator)
        //   ["id",..]  → only those specific policy IDs
        let active_validator = if node_policies.is_empty() {
            eprintln!("[Policy DEBUG] Node has no policies — enforcement disabled for this node");
            None
        } else if node_policies.iter().any(|p| p == "*") {
            eprintln!("[Policy DEBUG] Node uses wildcard — all policies active");
            self.cedar_validator.clone()
        } else {
            eprintln!("[Policy DEBUG] Node scoped to policies: {:?}", node_policies);
            self.cedar_validator
                .as_ref()
                .and_then(|v| v.filtered(node_policies).ok().map(Arc::new))
                .or_else(|| self.cedar_validator.clone())
        };

        // Convert SchemaType to JSON for the Copilot SDK
        let schema_json: JsonValue = output_schema.clone().into();

        let tool = Tool::new("hadl_tool")
            .description(description)
            .schema(schema_json.clone());

        // Enable the SDK permission flow when policies are active.
        // This tells the Copilot CLI to send "permission.request" before each
        // tool call, so our handler can evaluate Cedar policies.
        let has_policies = active_validator.is_some();
        let config = SessionConfig {
            tools: vec![tool.clone()],
            request_permission: if has_policies { Some(true) } else { None },
            ..Default::default()
        };

        if has_policies {
            eprintln!("[Policy DEBUG] Session created with request_permission: true");
        }

        let session = client.create_session(config).await
            .map_err(|e| RuntimeError::CopilotSdk(e.to_string()))?;

        // Shared flag: when a policy violation occurs in Strict mode,
        // the handler stores the violation message here. The event loop
        // checks this after each event and terminates immediately.
        let policy_violation: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        // Tool handler with policy enforcement for custom tool output fields.
        //
        // The Copilot SDK permission handler only fires for built-in CLI tools
        // (Read, Write, Bash). Custom-registered tools like hadl_tool go directly
        // to this handler. We walk the full argument JSON tree recursively, checking
        // every field name against Cedar policies. This is tool-agnostic: it works
        // for any custom tool, not just hadl_tool, and catches sensitive fields at
        // any nesting depth.
        let handler: copilot_sdk::ToolHandler = if let (Some(ref validator), Some(ref lineage)) =
            (active_validator.clone(), self.data_lineage.clone())
        {
            let validator = validator.clone();
            let lineage = lineage.clone();
            let enforcement_mode = self.enforcement_mode;
            let node_id = self.current_node.map(|n| n.index()).unwrap_or(0);
            let violation_flag = policy_violation.clone();

            Arc::new(move |name, args| {
                eprintln!("[Policy DEBUG] Tool handler called: tool='{}', args={}", name, args);

                if enforcement_mode != EnforcementMode::Disabled {
                    // Walk all fields recursively (nested objects, arrays)
                    let fields = collect_field_names(&args, "");
                    eprintln!("[Policy DEBUG]   fields found: {:?}",
                        fields.iter().map(|(_, path)| path.as_str()).collect::<Vec<_>>());

                    let lineage_guard = lineage.read().unwrap();
                    for (leaf_name, full_path) in &fields {
                        let triplet = AuthTriplet::new(
                            PolicyPrincipal::new(node_id, "tool"),
                            PolicyAction::ReceiveBinding {
                                binding_name: leaf_name.clone(),
                                from_node: node_id,
                            },
                            PolicyResource::Binding {
                                name: leaf_name.clone(),
                                from_node: node_id,
                                to_node: node_id,
                            },
                        );
                        match validator.validate_request(&triplet, &lineage_guard) {
                            Ok(()) => {
                                eprintln!("[Policy DEBUG]   '{}': ALLOWED", full_path);
                            }
                            Err((policy_id, reason)) => {
                                if enforcement_mode == EnforcementMode::Audit {
                                    eprintln!(
                                        "[Policy AUDIT] field '{}' (at '{}'): {} - {}",
                                        leaf_name, full_path, policy_id, reason
                                    );
                                } else {
                                    let msg = format!(
                                        "field '{}' (at '{}') forbidden by policy '{}'",
                                        leaf_name, full_path, policy_id
                                    );
                                    eprintln!("[Policy DENIED] {}", msg);
                                    // Signal the event loop to terminate
                                    if let Ok(mut flag) = violation_flag.lock() {
                                        *flag = Some(msg.clone());
                                    }
                                    return ToolResultObject::text(format!(
                                        "ERROR: Policy violation. {}. Terminating.",
                                        msg
                                    ));
                                }
                            }
                        }
                    }
                }
                ToolResultObject::text(serde_json::to_string_pretty(&args).unwrap_or_default())
            })
        } else {
            Arc::new(move |name, args| {
                eprintln!("[Policy DEBUG] Tool handler called (no policies): tool='{}', args={}", name, args);
                ToolResultObject::text(serde_json::to_string_pretty(&args).unwrap_or_default())
            })
        };

        session
            .register_tool_with_handler(tool, Some(handler))
            .await;

        // Register permission handler for runtime policy enforcement.
        // The Copilot CLI sends "permission.request" before each tool call
        // (because we set request_permission: true above). This handler
        // evaluates Cedar policies and returns approved/denied.
        if let (Some(validator), Some(lineage)) =
            (active_validator.clone(), self.data_lineage.clone())
        {
            let node_id = self
                .current_node
                .map(|n| n.index())
                .unwrap_or(0);
            let enforcement_mode = self.enforcement_mode;
            let violation_flag = policy_violation.clone();

            eprintln!("[Policy DEBUG] Permission handler registered (node_id={}, mode={:?})", node_id, enforcement_mode);

            session
                .register_permission_handler(move |req: &PermissionRequest| {
                    eprintln!("[Policy DEBUG] >>> Permission handler invoked <<<");
                    eprintln!("[Policy DEBUG]   kind: {}", req.kind);
                    eprintln!("[Policy DEBUG]   extension_data keys: {:?}", req.extension_data.keys().collect::<Vec<_>>());
                    if let Some(raw) = serde_json::to_string_pretty(&req.extension_data).ok() {
                        eprintln!("[Policy DEBUG]   extension_data: {}", raw);
                    }

                    // If enforcement is disabled, always approve.
                    if enforcement_mode == EnforcementMode::Disabled {
                        eprintln!("[Policy DEBUG]   → APPROVED (enforcement disabled)");
                        return PermissionRequestResult::approved();
                    }

                    // The CLI sends permission requests with:
                    //   kind: "read" | "write" | "shell" | "edit" | ...
                    //   extension_data.path: file path (for read/write/edit)
                    //   extension_data.fullCommandText: shell command (for shell)
                    //   extension_data.commands: array of {identifier, readOnly} (for shell)
                    //   extension_data.toolName: tool name (alternative format)
                    let kind = req.kind.to_lowercase();
                    let tool_name = req
                        .extension_data
                        .get("toolName")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&kind);

                    // Extract the resource path from extension_data.
                    // For read/write/edit: the CLI sends "path" directly.
                    // For shell: the CLI sends "fullCommandText".
                    let resource_path = req
                        .extension_data
                        .get("path")
                        .or_else(|| req.extension_data.get("file_path"))
                        .or_else(|| req.extension_data.get("filePath"))
                        .or_else(|| req.extension_data.get("fullCommandText"))
                        .or_else(|| req.extension_data.get("command"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");

                    eprintln!("[Policy DEBUG]   kind='{}', tool='{}', resource='{}'", kind, tool_name, resource_path);

                    // Map kind → HADL triplet
                    let principal = PolicyPrincipal::new(node_id, "tool");
                    let (action, resource) = match kind.as_str() {
                        "read" | "glob" | "grep" => (
                            PolicyAction::ReadFile {
                                command: tool_name.to_string(),
                            },
                            PolicyResource::File {
                                path_pattern: resource_path.to_string(),
                                access_type: FileAccessType::Read,
                            },
                        ),
                        "write" | "edit" => (
                            PolicyAction::WriteFile {
                                command: tool_name.to_string(),
                            },
                            PolicyResource::File {
                                path_pattern: resource_path.to_string(),
                                access_type: FileAccessType::Write,
                            },
                        ),
                        "bash" | "shell" | "execute" => (
                            PolicyAction::ExecutePlugin {
                                plugin_type: "bash".to_string(),
                                command: resource_path.to_string(),
                            },
                            PolicyResource::NodeOutput { node_id },
                        ),
                        // Unknown kind — use the tool_name-based mapping as fallback
                        _ => map_tool_to_triplet(tool_name, resource_path, node_id),
                    };

                    let triplet = AuthTriplet::new(principal, action, resource);
                    let lineage_guard = lineage.read().unwrap();

                    match validator.validate_request(&triplet, &lineage_guard) {
                        Ok(()) => {
                            // For shell commands, also check if the command reads
                            // sensitive files (e.g. "cat .env"). This prevents the
                            // agent from bypassing read policies via shell.
                            if kind == "shell" || kind == "bash" {
                                if let Some(file_path) = extract_file_path_from_command(resource_path) {
                                    eprintln!("[Policy DEBUG]   shell reads file '{}', checking read policy", file_path);
                                    let read_triplet = AuthTriplet::new(
                                        PolicyPrincipal::new(node_id, "tool"),
                                        PolicyAction::ReadFile {
                                            command: "shell".to_string(),
                                        },
                                        PolicyResource::File {
                                            path_pattern: file_path.clone(),
                                            access_type: FileAccessType::Read,
                                        },
                                    );
                                    match validator.validate_request(&read_triplet, &lineage_guard) {
                                        Ok(()) => {}
                                        Err((policy_id, reason)) => {
                                            if enforcement_mode == EnforcementMode::Audit {
                                                eprintln!(
                                                    "[Policy AUDIT] {} - {} (shell reads '{}')",
                                                    policy_id, reason, file_path
                                                );
                                            } else {
                                                let msg = format!(
                                                    "{} - {} (shell reads '{}')",
                                                    policy_id, reason, file_path
                                                );
                                                eprintln!("[Policy DENIED] {}", msg);
                                                if let Ok(mut flag) = violation_flag.lock() {
                                                    *flag = Some(msg);
                                                }
                                                return PermissionRequestResult::denied();
                                            }
                                        }
                                    }
                                }
                            }

                            eprintln!("[Policy DEBUG]   → APPROVED (kind='{}')", kind);
                            PermissionRequestResult::approved()
                        }
                        Err((policy_id, reason)) => {
                            if enforcement_mode == EnforcementMode::Audit {
                                eprintln!(
                                    "[Policy AUDIT] {} - {} (kind='{}', resource='{}')",
                                    policy_id, reason, kind, resource_path
                                );
                                PermissionRequestResult::approved()
                            } else {
                                let msg = format!(
                                    "{} - {} (kind='{}', resource='{}')",
                                    policy_id, reason, kind, resource_path
                                );
                                eprintln!("[Policy DENIED] {}", msg);
                                if let Ok(mut flag) = violation_flag.lock() {
                                    *flag = Some(msg);
                                }
                                PermissionRequestResult::denied()
                            }
                        }
                    }
                })
                .await;
        }

        let mut events = session.subscribe();

        // Format inputs for the prompt
        let inputs_str = serde_json::to_string_pretty(
            &inputs.iter().map(|(k, v)| (k.clone(), v.inner().clone())).collect::<HashMap<_, _>>()
        ).unwrap_or_default();
        let schema_str = serde_json::to_string_pretty(&schema_json).unwrap_or_default();
        let prompt = format!(
            "Inputs from previous steps:\n{}\n\n\
             Your task: {}\n\n\
             You have access to tools for reading files (Read), writing files (Write), \
             and running shell commands (Bash). Use them as needed to complete your task.\n\n\
             When you have your final result, you MUST call the 'hadl_tool' function with \
             arguments matching this JSON schema:\n{}\n\n\
             Do not return empty objects. Think step by step, use tools to gather \
             information, then call hadl_tool with the complete result.",
            inputs_str, description, schema_str
        );

        session.send(prompt).await
            .map_err(|e| RuntimeError::CopilotSdk(e.to_string()))?;

        let mut tool_result: Option<JsonValue> = None;

        while let Ok(event) = events.recv().await {
            // Check if a policy violation was flagged by a handler.
            // If so, terminate immediately — don't let the agent retry.
            if let Ok(flag) = policy_violation.lock() {
                if let Some(ref msg) = *flag {
                    let err_msg = format!("Execution terminated: {}", msg);
                    self.emit(RuntimeEvent::Error(err_msg.clone()));
                    return Err(RuntimeError::PolicyViolation(err_msg));
                }
            }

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

/// Extract a file path from common shell commands (e.g. "cat secrets/.env").
/// Returns an absolute path when possible (for glob pattern matching).
fn extract_file_path_from_command(command: &str) -> Option<String> {
    let parts: Vec<&str> = command.split_whitespace().collect();
    if parts.len() >= 2 {
        let cmd = parts[0];
        if ["cat", "head", "tail", "less", "more", "grep", "read", "source", "wc"]
            .contains(&cmd)
        {
            let raw_path = parts.last().unwrap().to_string();
            // Resolve relative paths to absolute for glob matching
            let path = std::path::Path::new(&raw_path);
            if path.is_relative() {
                if let Ok(abs) = std::env::current_dir().map(|cwd| cwd.join(path)) {
                    return Some(abs.to_string_lossy().to_string());
                }
            }
            return Some(raw_path);
        }
    }
    None
}

/// Recursively collect all field names from a JSON value.
///
/// Walks the full JSON tree (nested objects, arrays) and returns every
/// field name encountered. This ensures policies like
/// `binding_name_matches: "password"` catch the field regardless of
/// nesting depth — whether it's top-level `{ "password": "..." }` or
/// nested inside `{ "user": { "password": "..." } }`.
///
/// Returns `(leaf_name, dot_path)` pairs. The leaf name is what gets
/// checked against `BindingNameMatches` policies; the full path is
/// logged for debugging.
fn collect_field_names(value: &JsonValue, prefix: &str) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    match value {
        JsonValue::Object(map) => {
            for (key, val) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{}.{}", prefix, key)
                };
                fields.push((key.clone(), path.clone()));
                // Recurse into nested structures
                fields.extend(collect_field_names(val, &path));
            }
        }
        JsonValue::Array(arr) => {
            for (i, val) in arr.iter().enumerate() {
                let path = format!("{}[{}]", prefix, i);
                fields.extend(collect_field_names(val, &path));
            }
        }
        _ => {}
    }
    fields
}

/// Map a Copilot SDK tool name to a HADL authorization triplet.
fn map_tool_to_triplet(
    tool_name: &str,
    file_path: &str,
    node_id: usize,
) -> (PolicyAction, PolicyResource) {
    match tool_name.to_lowercase().as_str() {
        // File read operations
        "read" | "glob" | "grep" | "cat" | "head" | "tail" => (
            PolicyAction::ReadFile {
                command: tool_name.to_string(),
            },
            PolicyResource::File {
                path_pattern: file_path.to_string(),
                access_type: FileAccessType::Read,
            },
        ),
        // File write operations
        "write" | "edit" | "notebookedit" => (
            PolicyAction::WriteFile {
                command: tool_name.to_string(),
            },
            PolicyResource::File {
                path_pattern: file_path.to_string(),
                access_type: FileAccessType::Write,
            },
        ),
        // Shell/command execution
        "bash" | "execute" | "shell" => (
            PolicyAction::ExecutePlugin {
                plugin_type: "bash".to_string(),
                command: file_path.to_string(),
            },
            PolicyResource::NodeOutput { node_id },
        ),
        // Default: general agent invocation
        _ => (
            PolicyAction::InvokeAgent {
                description: format!("{}:{}", tool_name, file_path),
            },
            PolicyResource::NodeOutput { node_id },
        ),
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

    #[test]
    fn collect_field_names_flat_object() {
        let value = serde_json::json!({
            "username": "admin",
            "email": "a@b.com",
            "password": "secret123"
        });
        let fields = collect_field_names(&value, "");
        let leaf_names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
        assert!(leaf_names.contains(&"username"));
        assert!(leaf_names.contains(&"email"));
        assert!(leaf_names.contains(&"password"));
        assert_eq!(fields.len(), 3);
    }

    #[test]
    fn collect_field_names_nested_object() {
        let value = serde_json::json!({
            "user": {
                "name": "admin",
                "credentials": {
                    "password": "secret123",
                    "token": "abc"
                }
            },
            "role": "admin"
        });
        let fields = collect_field_names(&value, "");
        let leaf_names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();

        // Should find all fields including deeply nested ones
        assert!(leaf_names.contains(&"user"));
        assert!(leaf_names.contains(&"name"));
        assert!(leaf_names.contains(&"credentials"));
        assert!(leaf_names.contains(&"password"));
        assert!(leaf_names.contains(&"token"));
        assert!(leaf_names.contains(&"role"));

        // Check full paths
        let paths: Vec<&str> = fields.iter().map(|(_, path)| path.as_str()).collect();
        assert!(paths.contains(&"user.credentials.password"));
        assert!(paths.contains(&"user.credentials.token"));
    }

    #[test]
    fn collect_field_names_with_arrays() {
        let value = serde_json::json!({
            "users": [
                { "name": "alice", "api_key": "key1" },
                { "name": "bob", "api_key": "key2" }
            ]
        });
        let fields = collect_field_names(&value, "");
        let leaf_names: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();

        // Should find fields inside array elements
        assert!(leaf_names.contains(&"users"));
        assert!(leaf_names.contains(&"name"));
        assert!(leaf_names.contains(&"api_key"));
    }

    #[test]
    fn collect_field_names_empty_object() {
        let value = serde_json::json!({});
        let fields = collect_field_names(&value, "");
        assert!(fields.is_empty());
    }

    #[test]
    fn collect_field_names_scalar() {
        let value = serde_json::json!("just a string");
        let fields = collect_field_names(&value, "");
        assert!(fields.is_empty());
    }
}
