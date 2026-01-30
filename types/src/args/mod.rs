//! Argument types for state inputs.

use serde::{Deserialize, Serialize};

use crate::schema::SchemaType;

/// A named input argument for a state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Arg {
    /// The name of the input (used as binding target)
    pub name: String,
    /// The schema that validates this input
    pub schema: SchemaType,
}

impl Arg {
    /// Create a new argument with the given name and schema.
    pub fn new(name: impl Into<String>, schema: SchemaType) -> Self {
        Self {
            name: name.into(),
            schema,
        }
    }
}
