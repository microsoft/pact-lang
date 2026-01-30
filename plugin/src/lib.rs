//! Plugin system for HADL runtime.
//!
//! This crate provides the infrastructure for dynamically adding custom state types
//! to HADL graphs via plugins. Plugins implement the [`StateTrait`] and are registered
//! with a [`PluginManager`].
//!
//! # Example
//!
//! ```rust,ignore
//! use plugin::{PluginManager, StateTrait, PluginEventSender};
//! use std::sync::Arc;
//! use std::collections::HashMap;
//!
//! // Register a plugin
//! let mut manager = PluginManager::new();
//! manager.register(Arc::new(MyPlugin::new()));
//!
//! // Execute a plugin with named inputs and event channel
//! let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
//! let mut inputs = HashMap::new();
//! inputs.insert("x".to_string(), Value::from(42));
//! let result = manager.execute("my_plugin", "command", &inputs, &output_schema, tx).await?;
//! ```

mod manager;

pub use manager::PluginManager;

use async_trait::async_trait;
use std::collections::HashMap;
use tokio::sync::mpsc;
use types::{RuntimeError, RuntimeEvent, SchemaType, Value};

/// Channel sender for plugin events (stdout, stderr).
///
/// Plugins use this to emit streaming events during execution,
/// allowing real-time output display in the TUI dashboard.
pub type PluginEventSender = mpsc::UnboundedSender<RuntimeEvent>;

/// Trait for plugin state implementations.
///
/// Plugins provide custom execution logic for `State::Plugin` nodes in HADL graphs.
/// Each plugin is identified by a unique `plugin_type` string and implements an
/// async `eval` method that executes commands and produces validated output.
#[async_trait]
pub trait StateTrait: Send + Sync {
    /// Returns the unique identifier for this plugin type.
    ///
    /// This string is used to match `State::Plugin { plugin_type, .. }` nodes
    /// to their corresponding plugin implementation.
    ///
    /// # Examples
    ///
    /// - `"javascript"` for a JavaScript execution plugin
    /// - `"bash"` for a shell command plugin
    /// - `"python"` for a Python execution plugin
    fn plugin_type(&self) -> &'static str;

    /// Execute the given command with named inputs and validate output against schema.
    ///
    /// # Arguments
    ///
    /// * `command` - The command or code to execute
    /// * `inputs` - Named input values from predecessor nodes (keyed by input name)
    /// * `output_schema` - Expected output schema for validation
    /// * `events` - Channel to emit stdout/stderr events during execution
    ///
    /// # Returns
    ///
    /// The execution result as a `Value`, or a `RuntimeError` on failure.
    /// Plugins should emit `PluginStdout`/`PluginStderr` events via the channel
    /// for real-time output streaming while still returning the final result.
    async fn eval(
        &self,
        command: &str,
        inputs: &HashMap<String, Value>,
        output_schema: &SchemaType,
        events: PluginEventSender,
    ) -> Result<Value, RuntimeError>;
}
