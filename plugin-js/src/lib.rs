//! JavaScript plugin for HADL using the Boa engine.
//!
//! This crate provides a plugin that executes JavaScript code using the Boa JavaScript engine.
//! Console output (console.log, console.error) is captured and emitted as plugin events.
//!
//! # Example
//!
//! ```rust,ignore
//! use plugin::PluginManager;
//! use plugin_js::JsPlugin;
//! use std::sync::Arc;
//!
//! let mut manager = PluginManager::new();
//! manager.register(Arc::new(JsPlugin::new()));
//!
//! // Now graphs with State::Plugin { plugin_type: "javascript", ... } will work
//! ```

use std::collections::HashMap;

use async_trait::async_trait;
use boa_engine::{Context, JsValue, Source, js_string};
use boa_runtime::Console;
use plugin::{PluginEventSender, StateTrait};
use types::{RuntimeError, SchemaType, Value};

mod logger;
use logger::EventLogger;

/// JavaScript execution plugin using the Boa engine.
///
/// This plugin executes JavaScript code with each named input available as a global variable.
/// The last expression in the code is returned as the result.
/// Console output is captured and emitted as `PluginStdout`/`PluginStderr` events.
pub struct JsPlugin;

impl JsPlugin {
    /// Creates a new JavaScript plugin.
    pub fn new() -> Self {
        Self
    }
}

impl Default for JsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl StateTrait for JsPlugin {
    fn plugin_type(&self) -> &'static str {
        "javascript"
    }

    async fn eval(
        &self,
        command: &str,
        inputs: &HashMap<String, Value>,
        output_schema: &SchemaType,
        events: PluginEventSender,
    ) -> Result<Value, RuntimeError> {
        // Create a new Boa context
        let mut context = Context::default();

        // Register console with our custom logger
        let logger = EventLogger::new(events);
        Console::register_with_logger(&mut context, logger)
            .map_err(|e| RuntimeError::Plugin("javascript".to_string(), e.to_string()))?;

        // Set each named input as a global variable
        for (name, value) in inputs {
            let input_json = serde_json::to_string(value.inner())
                .map_err(|e| RuntimeError::Plugin("javascript".to_string(), e.to_string()))?;
            
            // Parse the input JSON in JavaScript and assign to a global variable
            let setup_code = format!("var {} = {};", name, input_json);
            context
                .eval(Source::from_bytes(&setup_code))
                .map_err(|e| RuntimeError::Plugin("javascript".to_string(), e.to_string()))?;
        }

        // Execute the user's command
        let result = context
            .eval(Source::from_bytes(command))
            .map_err(|e| RuntimeError::Plugin("javascript".to_string(), e.to_string()))?;

        // Convert result back to JSON Value
        let json_value = js_value_to_json(&result, &mut context)
            .map_err(|e| RuntimeError::Plugin("javascript".to_string(), e))?;

        let value = Value::new(json_value);

        // Validate against output schema
        value
            .validate(output_schema)
            .map_err(|e| RuntimeError::Plugin("javascript".to_string(), e.to_string()))?;

        Ok(value)
    }
}

/// Convert a Boa JsValue to a serde_json Value.
fn js_value_to_json(js_value: &JsValue, context: &mut Context) -> Result<serde_json::Value, String> {
    match js_value {
        JsValue::Null => Ok(serde_json::Value::Null),
        JsValue::Undefined => Ok(serde_json::Value::Null),
        JsValue::Boolean(b) => Ok(serde_json::Value::Bool(*b)),
        JsValue::Integer(n) => Ok(serde_json::Value::Number((*n).into())),
        JsValue::Rational(n) => {
            serde_json::Number::from_f64(*n)
                .map(serde_json::Value::Number)
                .ok_or_else(|| "Invalid float value".to_string())
        }
        JsValue::String(s) => Ok(serde_json::Value::String(s.to_std_string_escaped())),
        JsValue::Object(obj) => {
            // Check if it's an array
            if obj.is_array() {
                let length = obj
                    .get(js_string!("length"), context)
                    .map_err(|e| e.to_string())?;
                let len = length
                    .to_u32(context)
                    .map_err(|e| e.to_string())? as usize;

                let mut arr = Vec::with_capacity(len);
                for i in 0..len {
                    let elem = obj.get(i as u32, context).map_err(|e| e.to_string())?;
                    arr.push(js_value_to_json(&elem, context)?);
                }
                Ok(serde_json::Value::Array(arr))
            } else {
                // Regular object
                let keys = obj
                    .own_property_keys(context)
                    .map_err(|e| e.to_string())?;

                let mut map = serde_json::Map::new();
                for key in keys {
                    let key_str = key.to_string();
                    let value = obj.get(key, context).map_err(|e| e.to_string())?;
                    map.insert(key_str, js_value_to_json(&value, context)?);
                }
                Ok(serde_json::Value::Object(map))
            }
        }
        _ => Err(format!(
            "Unsupported JavaScript value type: {:?}",
            js_value.type_of()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;
    use types::RuntimeEvent;

    fn create_test_channel() -> (PluginEventSender, mpsc::UnboundedReceiver<RuntimeEvent>) {
        mpsc::unbounded_channel()
    }

    #[tokio::test]
    async fn test_js_plugin_simple() {
        let plugin = JsPlugin::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::integer();
        let (tx, _rx) = create_test_channel();

        let result = plugin.eval("1 + 2", &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap().inner(), &serde_json::json!(3));
    }

    #[tokio::test]
    async fn test_js_plugin_with_named_input() {
        let plugin = JsPlugin::new();
        let mut inputs = HashMap::new();
        inputs.insert("user".to_string(), Value::new(serde_json::json!({"name": "Alice"})));
        let output_schema = SchemaType::string();
        let (tx, _rx) = create_test_channel();

        let result = plugin
            .eval("user.name.toUpperCase()", &inputs, &output_schema, tx)
            .await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap().inner(), &serde_json::json!("ALICE"));
    }

    #[tokio::test]
    async fn test_js_plugin_multiple_inputs() {
        let plugin = JsPlugin::new();
        let mut inputs = HashMap::new();
        inputs.insert("a".to_string(), Value::new(serde_json::json!(10)));
        inputs.insert("b".to_string(), Value::new(serde_json::json!(5)));
        let output_schema = SchemaType::integer();
        let (tx, _rx) = create_test_channel();

        let result = plugin.eval("a + b", &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap().inner(), &serde_json::json!(15));
    }

    #[tokio::test]
    async fn test_js_plugin_string_result() {
        let plugin = JsPlugin::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::string();
        let (tx, _rx) = create_test_channel();

        let result = plugin.eval("'hello world'", &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap().inner(), &serde_json::json!("hello world"));
    }

    #[tokio::test]
    async fn test_js_plugin_object_result() {
        let plugin = JsPlugin::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::object(std::collections::HashMap::new());
        let (tx, _rx) = create_test_channel();

        let result = plugin.eval("({a: 1, b: 'two'})", &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        let value = result.unwrap();
        assert_eq!(value.inner().get("a"), Some(&serde_json::json!(1)));
        assert_eq!(value.inner().get("b"), Some(&serde_json::json!("two")));
    }

    #[tokio::test]
    async fn test_js_plugin_array_result() {
        let plugin = JsPlugin::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::array(SchemaType::integer());
        let (tx, _rx) = create_test_channel();

        let result = plugin.eval("[1, 2, 3]", &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap().inner(), &serde_json::json!([1, 2, 3]));
    }

    #[tokio::test]
    async fn test_js_plugin_syntax_error() {
        let plugin = JsPlugin::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::string();
        let (tx, _rx) = create_test_channel();

        let result = plugin
            .eval("this is not valid javascript {{{", &inputs, &output_schema, tx)
            .await;
        assert!(result.is_err());
        assert!(matches!(result, Err(RuntimeError::Plugin(_, _))));
    }

    #[tokio::test]
    async fn test_js_plugin_schema_validation_failure() {
        let plugin = JsPlugin::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::integer(); // Expect integer
        let (tx, _rx) = create_test_channel();

        let result = plugin.eval("'not an integer'", &inputs, &output_schema, tx).await; // Return string
        assert!(result.is_err());
        assert!(matches!(result, Err(RuntimeError::Plugin(_, _))));
    }

    #[tokio::test]
    async fn test_js_plugin_console_log() {
        let plugin = JsPlugin::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::integer();
        let (tx, mut rx) = create_test_channel();

        let result = plugin
            .eval("console.log('hello', 'world'); 42", &inputs, &output_schema, tx)
            .await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap().inner(), &serde_json::json!(42));

        // Check that console.log was captured
        let event = rx.try_recv().unwrap();
        match event {
            RuntimeEvent::PluginStdout(plugin_type, content) => {
                assert_eq!(plugin_type, "javascript");
                assert!(content.contains("hello"));
                assert!(content.contains("world"));
            }
            _ => panic!("Expected PluginStdout event"),
        }
    }

    #[tokio::test]
    async fn test_js_plugin_console_error() {
        let plugin = JsPlugin::new();
        let inputs = HashMap::new();
        let output_schema = SchemaType::integer();
        let (tx, mut rx) = create_test_channel();

        let result = plugin
            .eval("console.error('oops'); 42", &inputs, &output_schema, tx)
            .await;
        assert!(result.is_ok());

        // Check that console.error was captured
        let event = rx.try_recv().unwrap();
        match event {
            RuntimeEvent::PluginStderr(plugin_type, content) => {
                assert_eq!(plugin_type, "javascript");
                assert!(content.contains("oops"));
            }
            _ => panic!("Expected PluginStderr event"),
        }
    }

    #[test]
    fn test_js_plugin_type() {
        let plugin = JsPlugin::new();
        assert_eq!(plugin.plugin_type(), "javascript");
    }
}
