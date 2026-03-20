//! Authorization triplet types.
//!
//! Triplets are authorization facts: (Principal, Action, Resource).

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Resource {
    /// Output of a call site (for policies checking what a node produces)
    NodeOutput {
        node_id: usize,
    },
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
