//! Node state types for HADL graphs.

use serde::{Deserialize, Serialize};

use crate::schema::SchemaType;

/// A node state in the HADL graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum State {
    /// Prompts the user for input and validates against a JSON schema.
    User {
        prompt: String,
        schema: SchemaType,
    },
    /// Invokes a tool via Copilot SDK with the given description and schema.
    Tool {
        description: String,
        schema: SchemaType,
    },
}
