//! Event types for HADL runtime and dashboard communication.

use petgraph::graph::NodeIndex;

use crate::value::Value;

/// Trait for events that can be handled by the dashboard.
pub trait Event: Send + Clone + std::fmt::Debug {
    /// Returns the node this event relates to, if any.
    fn node(&self) -> Option<NodeIndex> {
        None
    }
}

/// Events emitted during runtime execution.
#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    /// Runtime started execution.
    Started,
    /// Moved to a new node.
    NodeEntered(NodeIndex),
    /// Waiting for user input with the given prompt.
    UserPrompt(String),
    /// User provided input.
    UserInput(Value),
    /// Tool is being executed.
    ToolExecuting(String),
    /// Tool execution completed.
    ToolComplete(Value),
    /// Plugin is being executed (plugin_type, command).
    PluginExecuting(String, String),
    /// Plugin stdout output (plugin_type, content).
    PluginStdout(String, String),
    /// Plugin stderr output (plugin_type, content).
    PluginStderr(String, String),
    /// Plugin execution completed.
    PluginComplete(Value),
    /// Reasoning/thinking text from Copilot (streaming delta).
    ReasoningDelta(String),
    /// Complete reasoning block.
    Reasoning(String),
    /// Assistant message delta (streaming).
    AssistantDelta(String),
    /// Execution completed successfully.
    Completed(Value),
    /// Execution encountered an error.
    Error(String),
}

impl Event for RuntimeEvent {
    fn node(&self) -> Option<NodeIndex> {
        match self {
            RuntimeEvent::NodeEntered(n) => Some(*n),
            _ => None,
        }
    }
}
