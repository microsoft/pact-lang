//! Authorization triplet types.
//!
//! Triplets are "dumb" authorization facts: (Principal, Action, Resource).
//! Data provenance is tracked separately via DataLineage and queried by policies.

use serde::{Deserialize, Serialize};

/// The principal (who) in an authorization request.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Principal {
    /// Call-site ID in the workflow
    pub node_id: usize,
    /// Node type (e.g. "user", "tool", "agent")
    pub node_type: String,
}

impl Principal {
    pub fn new(node_id: usize, node_type: impl Into<String>) -> Self {
        Self {
            node_id,
            node_type: node_type.into(),
        }
    }
}

/// The action (what) being performed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Executing an LLM tool call
    ExecuteTool {
        description: String,
    },
    /// Reading a file via the Copilot SDK
    ReadFile {
        command: String,
    },
    /// Writing a file via the Copilot SDK
    WriteFile {
        command: String,
    },
    /// Calling an LLM agent
    InvokeAgent {
        description: String,
    },
}

/// The resource (what is being acted upon).
/// Note: Provenance is NOT stored here - it's queried separately via DataLineage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Resource {
    /// A binding between nodes
    Binding {
        name: String,
        from_node: usize,
        to_node: usize,
    },
    /// A file being accessed
    File {
        /// File path pattern (may contain variables like $PATH)
        path_pattern: String,
        /// Whether this is a read or write
        access_type: FileAccessType,
    },
    /// Node output (for policies checking what a node produces)
    NodeOutput {
        node_id: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileAccessType {
    Read,
    Write,
}

/// Complete authorization triplet: (Principal, Action, Resource)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthTriplet {
    pub principal: Principal,
    pub action: Action,
    pub resource: Resource,
}

impl AuthTriplet {
    pub fn new(principal: Principal, action: Action, resource: Resource) -> Self {
        Self {
            principal,
            action,
            resource,
        }
    }
}
