//! Common types for HADL runtime and dashboard.

pub mod errors;
pub mod events;
pub mod has_schema;
pub mod schema;
pub mod value;

// Re-export main types
pub use errors::{DiagnosticReporter, RuntimeError, ValidationError, find_json_path_offset};
pub use events::{Event, RuntimeEvent};
pub use has_schema::{HasSchema, InferenceError};
pub use schema::SchemaType;
pub use value::Value;
