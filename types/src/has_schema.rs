//! The HasSchema trait for types that can be validated against and inferred from JSON Schema.

use serde::{Deserialize, Serialize};

use crate::errors::ValidationError;
use crate::schema::SchemaType;

/// Error that occurs during schema inference.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InferenceError {
    /// Cannot infer schema from this value.
    #[error("cannot infer schema from {0}")]
    CannotInfer(String),
    
    /// Heterogeneous array (mixed types).
    #[error("heterogeneous array: cannot infer single item schema")]
    HeterogeneousArray,
}

/// Trait for types that have an associated JSON Schema.
///
/// Types implementing this trait can:
/// - Be validated against a schema
/// - Have their schema inferred from their value/structure
pub trait HasSchema: Serialize + for<'de> Deserialize<'de> {
    /// Validate this value against a schema.
    fn validate(&self, schema: &SchemaType) -> Result<(), ValidationError>;
    
    /// Infer a schema from this value.
    fn infer(&self) -> Result<SchemaType, InferenceError>;
}
