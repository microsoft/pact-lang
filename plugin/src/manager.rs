//! Plugin manager for registering and executing plugins.

use std::collections::HashMap;
use std::sync::Arc;

use types::{RuntimeError, SchemaType, Value};

use crate::{PluginEventSender, StateTrait};

/// Manages plugin registration and execution.
///
/// The `PluginManager` maintains a registry of plugins indexed by their `plugin_type`.
/// When the runtime encounters a `State::Plugin` node, it uses the manager to
/// look up and execute the appropriate plugin.
#[derive(Default)]
pub struct PluginManager {
    registry: HashMap<String, Arc<dyn StateTrait>>,
}

impl PluginManager {
    /// Creates a new empty plugin manager.
    pub fn new() -> Self {
        Self {
            registry: HashMap::new(),
        }
    }

    /// Registers a plugin with the manager.
    ///
    /// The plugin's `plugin_type()` is used as the registry key.
    /// If a plugin with the same type is already registered, it will be replaced.
    pub fn register(&mut self, plugin: Arc<dyn StateTrait>) {
        let plugin_type = plugin.plugin_type().to_string();
        self.registry.insert(plugin_type, plugin);
    }

    /// Returns a reference to the plugin with the given type, if registered.
    pub fn get(&self, plugin_type: &str) -> Option<Arc<dyn StateTrait>> {
        self.registry.get(plugin_type).cloned()
    }

    /// Returns a list of all registered plugin types.
    pub fn list_plugins(&self) -> Vec<&str> {
        self.registry.keys().map(|s| s.as_str()).collect()
    }

    /// Returns the number of registered plugins.
    pub fn len(&self) -> usize {
        self.registry.len()
    }

    /// Returns true if no plugins are registered.
    pub fn is_empty(&self) -> bool {
        self.registry.is_empty()
    }

    /// Executes a plugin by type.
    ///
    /// Looks up the plugin by `plugin_type` and calls its `eval` method.
    ///
    /// # Arguments
    ///
    /// * `plugin_type` - The plugin identifier to execute
    /// * `command` - The command or code to run
    /// * `inputs` - Named input values from predecessor nodes
    /// * `output_schema` - Schema to validate the output against
    /// * `events` - Channel for streaming stdout/stderr events
    ///
    /// # Errors
    ///
    /// Returns `RuntimeError::PluginNotFound` if no plugin with the given type is registered.
    /// Returns `RuntimeError::Plugin` if the plugin execution fails.
    pub async fn execute(
        &self,
        plugin_type: &str,
        command: &str,
        inputs: &HashMap<String, Value>,
        output_schema: &SchemaType,
        events: PluginEventSender,
    ) -> Result<Value, RuntimeError> {
        let plugin = self
            .get(plugin_type)
            .ok_or_else(|| RuntimeError::PluginNotFound(plugin_type.to_string()))?;

        plugin.eval(command, inputs, output_schema, events).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use tokio::sync::mpsc;
    use types::RuntimeEvent;

    struct MockPlugin;

    #[async_trait]
    impl StateTrait for MockPlugin {
        fn plugin_type(&self) -> &'static str {
            "mock"
        }

        async fn eval(
            &self,
            command: &str,
            inputs: &HashMap<String, Value>,
            _output_schema: &SchemaType,
            events: PluginEventSender,
        ) -> Result<Value, RuntimeError> {
            // Emit a stdout event to test the channel
            let _ = events.send(RuntimeEvent::PluginStdout(
                "mock".to_string(),
                format!("executing: {} with {} inputs", command, inputs.len()),
            ));
            Ok(Value::string(format!("executed: {}", command)))
        }
    }

    #[test]
    fn test_plugin_manager_new() {
        let manager = PluginManager::new();
        assert!(manager.is_empty());
        assert_eq!(manager.len(), 0);
    }

    #[test]
    fn test_plugin_manager_register() {
        let mut manager = PluginManager::new();
        manager.register(Arc::new(MockPlugin));
        
        assert!(!manager.is_empty());
        assert_eq!(manager.len(), 1);
        assert!(manager.get("mock").is_some());
        assert!(manager.get("nonexistent").is_none());
    }

    #[test]
    fn test_plugin_manager_list_plugins() {
        let mut manager = PluginManager::new();
        manager.register(Arc::new(MockPlugin));
        
        let plugins = manager.list_plugins();
        assert_eq!(plugins, vec!["mock"]);
    }

    #[tokio::test]
    async fn test_plugin_manager_execute() {
        let mut manager = PluginManager::new();
        manager.register(Arc::new(MockPlugin));

        let mut inputs = HashMap::new();
        inputs.insert("x".to_string(), Value::from(42));
        let output_schema = SchemaType::string();
        let (tx, mut rx) = mpsc::unbounded_channel();

        let result = manager.execute("mock", "test command", &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        
        let value = result.unwrap();
        assert_eq!(value.inner().as_str(), Some("executed: test command"));

        // Check that the stdout event was emitted
        let event = rx.try_recv().unwrap();
        assert!(matches!(event, RuntimeEvent::PluginStdout(_, _)));
    }

    #[tokio::test]
    async fn test_plugin_manager_execute_not_found() {
        let manager = PluginManager::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::string();
        let (tx, _rx) = mpsc::unbounded_channel();

        let result = manager.execute("nonexistent", "test", &inputs, &output_schema, tx).await;
        assert!(matches!(result, Err(RuntimeError::PluginNotFound(_))));
    }
}
