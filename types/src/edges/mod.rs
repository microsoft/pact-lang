//! Edge types for HADL graphs.

use serde::{Deserialize, Serialize};

/// Edge types representing execution outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    /// Success path - continue to next state.
    Ok,
    /// Error/rejection path - typically leads to recovery or retry.
    Err,
}
