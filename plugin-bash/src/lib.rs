//! Bash/Shell plugin for HADL.
//!
//! This crate provides a plugin that executes shell commands with streaming output.
//! On Unix, it uses a pseudo-terminal (PTY) for proper terminal emulation.
//! On Windows, it uses tokio::process with streamed output.
//!
//! # Example
//!
//! ```rust,ignore
//! use plugin::PluginManager;
//! use plugin_bash::BashPlugin;
//! use std::sync::Arc;
//!
//! let mut manager = PluginManager::new();
//! manager.register(Arc::new(BashPlugin::default()));
//!
//! // Now graphs with State::Plugin { plugin_type: "bash", ... } will work
//! ```

use std::collections::HashMap;

use async_trait::async_trait;
use plugin::{PluginEventSender, StateTrait};
use types::{RuntimeError, RuntimeEvent, SchemaType, Value};

#[cfg(not(windows))]
use portable_pty::{CommandBuilder, NativePtySystem, PtySize, PtySystem};
#[cfg(not(windows))]
use std::io::Read;

#[cfg(windows)]
use tokio::process::Command;

/// Shell command execution plugin with streaming output.
///
/// This plugin executes shell commands with each named input available as:
/// - An environment variable with UPPERCASE name (e.g., `NAME`, `COUNT`)
/// - The value serialized as JSON string
///
/// Output is streamed as `PluginStdout` events, and the final accumulated
/// stdout is parsed as JSON for the result.
pub struct BashPlugin {
    /// The shell to use for execution.
    shell: String,
    /// Shell argument for passing command string.
    shell_arg: String,
}

impl BashPlugin {
    /// Creates a new Bash plugin with the specified shell.
    pub fn new(shell: impl Into<String>, shell_arg: impl Into<String>) -> Self {
        Self {
            shell: shell.into(),
            shell_arg: shell_arg.into(),
        }
    }

    /// Creates a Bash plugin for Unix-like systems (bash -c).
    pub fn unix() -> Self {
        Self::new("/bin/bash", "-c")
    }

    /// Creates a Bash plugin for Windows (cmd /C).
    pub fn windows() -> Self {
        Self::new("cmd", "/C")
    }

    /// Creates a Bash plugin for PowerShell.
    pub fn powershell() -> Self {
        Self::new("powershell", "-Command")
    }

    /// Creates a Bash plugin for Cygwin bash on Windows.
    pub fn cygwin() -> Self {
        Self::new("bash", "-c")
    }
}

impl Default for BashPlugin {
    fn default() -> Self {
        #[cfg(windows)]
        {
            // Use Cygwin bash on Windows (assumes bash is in PATH)
            Self::cygwin()
        }
        #[cfg(not(windows))]
        {
            Self::unix()
        }
    }
}

#[async_trait]
impl StateTrait for BashPlugin {
    fn plugin_type(&self) -> &'static str {
        "bash"
    }

    async fn eval(
        &self,
        command: &str,
        inputs: &HashMap<String, Value>,
        output_schema: &SchemaType,
        events: PluginEventSender,
    ) -> Result<Value, RuntimeError> {
        // Convert named inputs to environment variables
        let env_vars: HashMap<String, String> = inputs
            .iter()
            .map(|(name, value)| {
                let env_name = name.to_uppercase();
                let env_value = serde_json::to_string(value.inner()).unwrap_or_default();
                (env_name, env_value)
            })
            .collect();

        #[cfg(windows)]
        let (output, exit_code) = execute_windows(&self.shell, &self.shell_arg, command, &env_vars, events).await?;

        #[cfg(not(windows))]
        let (output, exit_code) = {
            let shell = self.shell.clone();
            let shell_arg = self.shell_arg.clone();
            let command = command.to_string();
            tokio::task::spawn_blocking(move || {
                execute_with_pty(&shell, &shell_arg, &command, &env_vars, events)
            })
            .await
            .map_err(|e| RuntimeError::Plugin("bash".to_string(), format!("Task join error: {}", e)))??
        };

        // Check for execution errors
        if exit_code != 0 {
            return Err(RuntimeError::Plugin(
                "bash".to_string(),
                format!("Command exited with code {}", exit_code),
            ));
        }

        // Parse stdout as JSON
        let stdout_trimmed = output.trim();
        let json_value: serde_json::Value = if stdout_trimmed.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(stdout_trimmed).unwrap_or_else(|_| {
                // If not valid JSON, treat as string
                serde_json::Value::String(stdout_trimmed.to_string())
            })
        };

        let value = Value::new(json_value);

        // Validate against output schema
        value
            .validate(output_schema)
            .map_err(|e| RuntimeError::Plugin("bash".to_string(), e.to_string()))?;

        Ok(value)
    }
}

/// Windows implementation using tokio::process (simpler, no PTY)
#[cfg(windows)]
async fn execute_windows(
    shell: &str,
    shell_arg: &str,
    command: &str,
    env_vars: &HashMap<String, String>,
    events: PluginEventSender,
) -> Result<(String, i32), RuntimeError> {
    let mut cmd = Command::new(shell);
    cmd.arg(shell_arg);
    cmd.arg(command);
    
    // Set each input as an environment variable
    for (name, value) in env_vars {
        cmd.env(name, value);
    }
    
    let output = cmd
        .output()
        .await
        .map_err(|e| RuntimeError::Plugin("bash".to_string(), e.to_string()))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    // Emit events for stdout/stderr
    if !stdout.is_empty() {
        let _ = events.send(RuntimeEvent::PluginStdout("bash".to_string(), stdout.clone()));
    }
    if !stderr.is_empty() {
        let _ = events.send(RuntimeEvent::PluginStderr("bash".to_string(), stderr));
    }

    let exit_code = output.status.code().unwrap_or(-1);
    Ok((stdout, exit_code))
}

/// Unix implementation using PTY for streaming output
#[cfg(not(windows))]
fn execute_with_pty(
    shell: &str,
    shell_arg: &str,
    command: &str,
    env_vars: &HashMap<String, String>,
    events: PluginEventSender,
) -> Result<(String, i32), RuntimeError> {
    let pty_system = NativePtySystem::default();

    // Create a new PTY pair
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| RuntimeError::Plugin("bash".to_string(), format!("Failed to open PTY: {}", e)))?;

    // Build the command
    let mut cmd = CommandBuilder::new(shell);
    cmd.arg(shell_arg);
    cmd.arg(command);
    
    // Set each input as an environment variable
    for (name, value) in env_vars {
        cmd.env(name, value);
    }

    // Spawn the child process
    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| RuntimeError::Plugin("bash".to_string(), format!("Failed to spawn: {}", e)))?;

    // Drop the slave so we can detect when the child exits
    drop(pair.slave);

    // Get a reader from the master
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| RuntimeError::Plugin("bash".to_string(), format!("Failed to get reader: {}", e)))?;

    // Read output in chunks, emitting events
    let mut accumulated = String::new();
    let mut buffer = [0u8; 1024];

    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break, // EOF
            Ok(n) => {
                let chunk = String::from_utf8_lossy(&buffer[..n]).to_string();
                accumulated.push_str(&chunk);

                // Emit stdout event
                let _ = events.send(RuntimeEvent::PluginStdout(
                    "bash".to_string(),
                    chunk,
                ));
            }
            Err(e) => {
                // On Unix, broken pipe often means the child exited
                if e.kind() == std::io::ErrorKind::BrokenPipe {
                    break;
                }
                return Err(RuntimeError::Plugin(
                    "bash".to_string(),
                    format!("Read error: {}", e),
                ));
            }
        }
    }

    // Wait for the child to exit
    let status = child
        .wait()
        .map_err(|e| RuntimeError::Plugin("bash".to_string(), format!("Wait error: {}", e)))?;

    let exit_code = status.exit_code() as i32;

    Ok((accumulated, exit_code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    fn create_test_channel() -> (PluginEventSender, mpsc::UnboundedReceiver<RuntimeEvent>) {
        mpsc::unbounded_channel()
    }

    #[tokio::test]
    async fn test_bash_plugin_echo() {
        let plugin = BashPlugin::default();
        let inputs = HashMap::new();
        let output_schema = SchemaType::string();
        let (tx, mut rx) = create_test_channel();

        #[cfg(windows)]
        let command = "echo hello";
        #[cfg(not(windows))]
        let command = "echo hello";

        let result = plugin.eval(command, &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        let value = result.unwrap();
        assert!(value.inner().as_str().unwrap().contains("hello"));

        // Check that stdout events were emitted
        let event = rx.try_recv();
        assert!(event.is_ok());
    }

    #[tokio::test]
    #[cfg(not(windows))] // JSON quoting differs on Windows cmd.exe
    async fn test_bash_plugin_json_output() {
        let plugin = BashPlugin::default();
        let inputs = HashMap::new();
        let output_schema = SchemaType::object(std::collections::HashMap::new());
        let (tx, _rx) = create_test_channel();

        let command = "echo '{\"key\": \"value\"}'";

        let result = plugin.eval(command, &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        let value = result.unwrap();
        assert_eq!(value.inner().get("key"), Some(&serde_json::json!("value")));
    }

    #[tokio::test]
    #[cfg(not(windows))] // Environment variable expansion differs on Windows
    async fn test_bash_plugin_with_named_input() {
        let plugin = BashPlugin::default();
        let mut inputs = HashMap::new();
        inputs.insert("name".to_string(), Value::string("Alice"));
        let output_schema = SchemaType::string();
        let (tx, _rx) = create_test_channel();

        // NAME env var contains JSON-serialized string (with quotes)
        let command = "echo $NAME";

        let result = plugin.eval(command, &inputs, &output_schema, tx).await;
        assert!(result.is_ok());
        let value = result.unwrap();
        assert!(value.inner().as_str().unwrap().contains("Alice"));
    }

    #[tokio::test]
    async fn test_bash_plugin_command_failure() {
        let plugin = BashPlugin::default();
        let inputs = HashMap::new();
        let output_schema = SchemaType::string();
        let (tx, _rx) = create_test_channel();

        #[cfg(windows)]
        let command = "exit 1";
        #[cfg(not(windows))]
        let command = "exit 1";

        let result = plugin.eval(command, &inputs, &output_schema, tx).await;
        assert!(result.is_err());
        assert!(matches!(result, Err(RuntimeError::Plugin(_, _))));
    }

    #[test]
    fn test_bash_plugin_type() {
        let plugin = BashPlugin::default();
        assert_eq!(plugin.plugin_type(), "bash");
    }

    #[test]
    fn test_bash_plugin_constructors() {
        let unix = BashPlugin::unix();
        assert_eq!(unix.shell, "/bin/bash");
        assert_eq!(unix.shell_arg, "-c");

        let windows = BashPlugin::windows();
        assert_eq!(windows.shell, "cmd");
        assert_eq!(windows.shell_arg, "/C");

        let powershell = BashPlugin::powershell();
        assert_eq!(powershell.shell, "powershell");
        assert_eq!(powershell.shell_arg, "-Command");

        let cygwin = BashPlugin::cygwin();
        assert_eq!(cygwin.shell, "bash");
        assert_eq!(cygwin.shell_arg, "-c");
    }
}
