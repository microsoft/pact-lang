//! Node state types for HADL graphs.

use serde::{Deserialize, Serialize};

use crate::args::Arg;
use crate::schema::SchemaType;

/// A node state in the HADL graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum State {
    /// Prompts the user for input and validates against a JSON schema.
    User {
        prompt: String,
        /// Named inputs (omit or empty for entry nodes)
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        inputs: Vec<Arg>,
        /// Output schema for validation
        output: SchemaType,
    },
    /// Invokes a tool via Copilot SDK with the given description and schema.
    Tool {
        description: String,
        /// Policy IDs to enforce for this node.
        /// `[]` = no policies, `["*"]` = all policies, `["id1", ...]` = specific policies.
        #[serde(default)]
        policies: Vec<String>,
        /// Named inputs (omit or empty for entry nodes)
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        inputs: Vec<Arg>,
        /// Output schema for validation
        output: SchemaType,
    },
    /// Executes a plugin identified by `plugin_type`, resolved via PluginManager at runtime.
    Plugin {
        /// Plugin identifier (e.g., "javascript", "bash")
        plugin_type: String,
        /// Command or code to execute
        command: String,
        /// Named inputs (omit or empty for entry nodes)
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        inputs: Vec<Arg>,
        /// Output schema for validation
        output: SchemaType,
    },
}

impl State {
    /// Get the inputs for this state.
    pub fn inputs(&self) -> &[Arg] {
        match self {
            State::User { inputs, .. } => inputs,
            State::Tool { inputs, .. } => inputs,
            State::Plugin { inputs, .. } => inputs,
        }
    }

    /// Get the per-node policy IDs (empty for User/Plugin states).
    pub fn policies(&self) -> &[String] {
        match self {
            State::Tool { policies, .. } => policies,
            _ => &[],
        }
    }

    /// Get the output schema for this state.
    pub fn output(&self) -> &SchemaType {
        match self {
            State::User { output, .. } => output,
            State::Tool { output, .. } => output,
            State::Plugin { output, .. } => output,
        }
    }
}
