//! Edge types for HADL graphs.

/// Edge types representing execution outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// Success path - continue to next state.
    Ok,
    /// Error/rejection path - typically leads to recovery or retry.
    Err,
}
