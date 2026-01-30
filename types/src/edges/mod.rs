//! Edge types for HADL graphs.

use serde::{Deserialize, Serialize};

/// Edge kind representing execution outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    /// Success path - continue to next state.
    Ok,
    /// Error/rejection path - typically leads to recovery or retry.
    Err,
}

/// An edge connecting two nodes with a binding to a target input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    /// The kind of edge (ok or err)
    #[serde(rename = "edge")]
    pub kind: EdgeKind,
    /// The name of the input on the target node this edge binds to
    pub binding: String,
}

impl Edge {
    /// Create a new success edge with the given binding.
    pub fn ok(binding: impl Into<String>) -> Self {
        Self {
            kind: EdgeKind::Ok,
            binding: binding.into(),
        }
    }

    /// Create a new error edge with the given binding.
    pub fn err(binding: impl Into<String>) -> Self {
        Self {
            kind: EdgeKind::Err,
            binding: binding.into(),
        }
    }

    /// Check if this is a success edge.
    pub fn is_ok(&self) -> bool {
        self.kind == EdgeKind::Ok
    }

    /// Check if this is an error edge.
    pub fn is_err(&self) -> bool {
        self.kind == EdgeKind::Err
    }
}

// Legacy support: allow EdgeKind to be used where Edge was expected in simple cases
impl From<EdgeKind> for Edge {
    fn from(kind: EdgeKind) -> Self {
        // Default binding for legacy code - will be validated at graph level
        Self {
            kind,
            binding: String::new(),
        }
    }
}
