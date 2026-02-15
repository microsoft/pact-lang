//! Error types for HADL.

pub mod diagnostics;

use thiserror::Error;

pub use diagnostics::{DiagnosticReporter, find_json_path_offset};

/// Errors that can occur during JSON Schema validation.
#[derive(Debug, Error, Clone)]
pub enum ValidationError {
    #[error("Type mismatch: expected {expected}, found {found}")]
    TypeMismatch { expected: String, found: String },

    #[error("Value {value} is out of range (min: {minimum:?}, max: {maximum:?})")]
    OutOfRange {
        value: String,
        minimum: Option<String>,
        maximum: Option<String>,
    },

    #[error("String length {length} is invalid (min: {min_length:?}, max: {max_length:?})")]
    StringLength {
        length: u32,
        min_length: Option<u32>,
        max_length: Option<u32>,
    },

    #[error("Array length {length} is invalid (min: {min_items:?}, max: {max_items:?})")]
    ArrayLength {
        length: u32,
        min_items: Option<u32>,
        max_items: Option<u32>,
    },

    #[error("Value \"{value}\" does not match pattern \"{pattern}\"")]
    PatternMismatch { value: String, pattern: String },

    #[error("Invalid regex pattern \"{pattern}\": {error}")]
    InvalidPattern { pattern: String, error: String },

    #[error("Value \"{value}\" is not one of allowed values: {allowed:?}")]
    EnumMismatch { value: String, allowed: Vec<String> },

    #[error("Error in array item {index}: {error}")]
    ArrayItem {
        index: usize,
        #[source]
        error: Box<ValidationError>,
    },

    #[error("Error in property \"{property}\": {error}")]
    ObjectProperty {
        property: String,
        #[source]
        error: Box<ValidationError>,
    },
}

/// Errors that can occur during HADL runtime execution.
#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("Graph has no start node")]
    NoStartNode,

    #[error("Invalid node index")]
    InvalidNode,

    #[error("Schema conversion error: {0}")]
    SchemaConversion(String),

    #[error("Schema validation failed: {0}")]
    SchemaValidation(#[from] ValidationError),

    #[error("Input error: {0}")]
    Input(String),

    #[error("Copilot SDK error: {0}")]
    CopilotSdk(String),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Plugin not found: {0}")]
    PluginNotFound(String),

    #[error("Plugin error ({0}): {1}")]
    Plugin(String, String),

    #[error("Policy violation: {0}")]
    PolicyViolation(String),
}

