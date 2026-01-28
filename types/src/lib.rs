//! Common types for HADL runtime and dashboard.

use petgraph::graph::NodeIndex;
use serde_json::Value as JsonValue;
use std::fmt;

/// A wrapper around serde_json::Value that recursively expands
/// string values containing valid JSON when displayed.
#[derive(Debug, Clone, PartialEq)]
pub struct HadlJson(JsonValue);

impl HadlJson {
    /// Create a new HadlJson from a serde_json::Value.
    pub fn new(value: JsonValue) -> Self {
        Self(value)
    }

    /// Get the inner serde_json::Value.
    pub fn inner(&self) -> &JsonValue {
        &self.0
    }

    /// Consume and return the inner serde_json::Value.
    pub fn into_inner(self) -> JsonValue {
        self.0
    }

    /// Pretty-print the JSON, recursively expanding any string values
    /// that contain valid JSON.
    pub fn pretty(&self) -> String {
        let expanded = Self::expand_json_strings(self.0.clone());
        serde_json::to_string_pretty(&expanded).unwrap_or_else(|_| self.0.to_string())
    }

    /// Recursively expand string values that contain valid JSON.
    fn expand_json_strings(value: JsonValue) -> JsonValue {
        match value {
            JsonValue::String(s) => {
                // Try to parse string as JSON
                if let Ok(parsed) = serde_json::from_str::<JsonValue>(&s) {
                    // Recursively expand nested JSON strings
                    Self::expand_json_strings(parsed)
                } else {
                    JsonValue::String(s)
                }
            }
            JsonValue::Object(map) => {
                let expanded: serde_json::Map<String, JsonValue> = map
                    .into_iter()
                    .map(|(k, v)| (k, Self::expand_json_strings(v)))
                    .collect();
                JsonValue::Object(expanded)
            }
            JsonValue::Array(arr) => {
                let expanded: Vec<JsonValue> = arr
                    .into_iter()
                    .map(Self::expand_json_strings)
                    .collect();
                JsonValue::Array(expanded)
            }
            other => other,
        }
    }
}

impl fmt::Display for HadlJson {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.pretty())
    }
}

impl From<JsonValue> for HadlJson {
    fn from(value: JsonValue) -> Self {
        Self::new(value)
    }
}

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

impl Event for RuntimeEvent {
    fn node(&self) -> Option<NodeIndex> {
        match self {
            RuntimeEvent::NodeEntered(n) => Some(*n),
            _ => None,
        }
    }
}
