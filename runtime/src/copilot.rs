//! Copilot SDK client wrapper for HADL runtime.
//!
//! Provides `CopilotClient` which wraps `copilot_sdk::Client` + `Session`
//! and exposes `tool_call()` / `agent_call()` methods that translate
//! LLM responses back into JSON values.
//!
//! Two modes:
//! - **Headless** (default): uses `session.send_and_wait()` — simple, no events.
//! - **Streaming**: uses manual event loop — emits `RuntimeEvent` deltas for TUI.

use std::sync::Arc;

use serde_json::Value as JsonValue;
use tokio::sync::mpsc;

use copilot_sdk::{
    Client, SessionConfig, SessionEventData, SystemMessageConfig, SystemMessageMode,
};
use types::RuntimeEvent;

const TOOL_SYSTEM_PROMPT: &str = "\
You are a function executor inside a programming language runtime. \
Return ONLY the raw result value. No markdown, no explanation, no code fences. \
If the result is structured data, return valid JSON. \
If the result is a simple value, return it directly (e.g. 4, true, \"hello\").";

const AGENT_SYSTEM_PROMPT: &str = "\
You are an autonomous agent inside a programming language runtime. \
Follow the instructions and return ONLY the raw result value. \
No markdown, no explanation, no code fences. \
If the result is structured data, return valid JSON.";

/// Wrapper around the Copilot SDK for tool and agent calls.
pub struct CopilotClient {
    client: Client,
    tool_session: Arc<copilot_sdk::Session>,
    agent_session: Arc<copilot_sdk::Session>,
    event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
    streaming: bool,
}

/// Error from Copilot SDK operations.
#[derive(Debug, thiserror::Error)]
pub enum CopilotError {
    #[error("copilot sdk error: {0}")]
    Sdk(String),
    #[error("copilot session error: {0}")]
    Session(String),
    #[error("json parse error: {0}")]
    JsonParse(String),
}

impl CopilotError {
    /// Return a user-friendly diagnostic message with troubleshooting steps.
    pub fn diagnostic(&self) -> String {
        let base = self.to_string();
        let hint = if base.contains("not found") || base.contains("No such file") {
            "The `copilot` binary was not found.\n\
             Install Copilot CLI: https://docs.github.com/en/copilot/using-github-copilot/using-github-copilot-in-the-command-line"
        } else if base.contains("auth") || base.contains("401") || base.contains("403") {
            "Authentication failed. Try:\n  gh auth login\n  gh auth status"
        } else if base.contains("timeout") || base.contains("timed out") {
            "Connection timed out. Check your internet connection and try again."
        } else if base.contains("connection") || base.contains("ECONNREFUSED") {
            "Could not connect to Copilot service. Check your network connection."
        } else {
            return base;
        };
        format!("{base}\n\n{hint}")
    }
}

impl CopilotClient {
    /// Initialize the Copilot SDK client and create sessions.
    ///
    /// Creates two sessions: one for tool calls (with a strict JSON system prompt)
    /// and one for agent calls (with a more flexible prompt).
    ///
    /// Set `streaming` to `true` when using with TUI (events will be emitted).
    pub async fn init(
        event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
    ) -> Result<Self, CopilotError> {
        Self::init_with_streaming(event_tx, false).await
    }

    /// Initialize with explicit streaming mode.
    pub async fn init_with_streaming(
        event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
        streaming: bool,
    ) -> Result<Self, CopilotError> {
        let client = Client::builder()
            .use_stdio(true)
            .build()
            .map_err(|e| CopilotError::Sdk(e.to_string()))?;

        client
            .start()
            .await
            .map_err(|e| CopilotError::Sdk(e.to_string()))?;

        let tool_config = SessionConfig {
            system_message: Some(SystemMessageConfig {
                mode: Some(SystemMessageMode::Replace),
                content: Some(TOOL_SYSTEM_PROMPT.to_string()),
            }),
            ..Default::default()
        };

        let agent_config = SessionConfig {
            system_message: Some(SystemMessageConfig {
                mode: Some(SystemMessageMode::Replace),
                content: Some(AGENT_SYSTEM_PROMPT.to_string()),
            }),
            ..Default::default()
        };

        let tool_session = client
            .create_session(tool_config)
            .await
            .map_err(|e| CopilotError::Sdk(e.to_string()))?;

        let agent_session = client
            .create_session(agent_config)
            .await
            .map_err(|e| CopilotError::Sdk(e.to_string()))?;

        Ok(Self {
            client,
            tool_session,
            agent_session,
            event_tx,
            streaming,
        })
    }

    fn emit(&self, event: RuntimeEvent) {
        if let Some(tx) = &self.event_tx {
            let _ = tx.send(event);
        }
    }

    /// Send a prompt and collect the response (streaming mode — emits events).
    async fn send_streaming(
        &self,
        session: &copilot_sdk::Session,
        prompt: &str,
    ) -> Result<String, CopilotError> {
        let mut events = session.subscribe();

        session
            .send(prompt)
            .await
            .map_err(|e| CopilotError::Session(e.to_string()))?;

        let mut response = String::new();

        loop {
            let event = events
                .recv()
                .await
                .map_err(|e| CopilotError::Session(e.to_string()))?;

            match &event.data {
                SessionEventData::AssistantReasoningDelta(delta) => {
                    self.emit(RuntimeEvent::ReasoningDelta(delta.delta_content.clone()));
                }
                SessionEventData::AssistantReasoning(reasoning) => {
                    self.emit(RuntimeEvent::Reasoning(reasoning.content.clone()));
                }
                SessionEventData::AssistantMessageDelta(delta) => {
                    self.emit(RuntimeEvent::AssistantDelta(delta.delta_content.clone()));
                }
                SessionEventData::AssistantMessage(msg) => {
                    response = msg.content.clone();
                }
                SessionEventData::SessionIdle(_) => break,
                SessionEventData::SessionError(err) => {
                    return Err(CopilotError::Session(err.message.clone()));
                }
                _ => {}
            }
        }

        Ok(response)
    }

    /// Send a prompt and collect the response (headless mode — simple).
    async fn send_headless(
        &self,
        session: &copilot_sdk::Session,
        prompt: &str,
    ) -> Result<String, CopilotError> {
        session
            .send_and_collect(prompt, None)
            .await
            .map_err(|e| CopilotError::Session(e.to_string()))
    }

    /// Send a prompt to a session, choosing streaming or headless mode.
    async fn send(
        &self,
        session: &copilot_sdk::Session,
        prompt: &str,
    ) -> Result<String, CopilotError> {
        if self.streaming {
            self.send_streaming(session, prompt).await
        } else {
            self.send_headless(session, prompt).await
        }
    }

    /// Execute a tool call: send the description as a prompt and parse the response.
    pub async fn tool_call(&self, description: &str) -> Result<JsonValue, CopilotError> {
        let response = self.send(&self.tool_session, description).await?;
        Ok(parse_response(&response))
    }

    /// Execute an agent call: send the instruction as a prompt and return the response.
    pub async fn agent_call(&self, instruction: &str) -> Result<JsonValue, CopilotError> {
        let response = self.send(&self.agent_session, instruction).await?;
        Ok(parse_response(&response))
    }

    /// Gracefully shut down the client and subprocess.
    pub async fn shutdown(self) {
        let _ = self.client.stop().await;
    }
}

/// Try to parse a response as JSON; fall back to string value.
fn parse_response(response: &str) -> JsonValue {
    let trimmed = response.trim();

    // Try to parse as raw JSON first
    if let Ok(val) = serde_json::from_str::<JsonValue>(trimmed) {
        return val;
    }

    // Try to extract JSON from markdown code blocks
    if let Some(json_block) = extract_json_block(trimmed) {
        if let Ok(val) = serde_json::from_str::<JsonValue>(json_block) {
            return val;
        }
    }

    // Fall back to string
    JsonValue::String(trimmed.to_string())
}

/// Extract JSON from a markdown ``` code block.
fn extract_json_block(s: &str) -> Option<&str> {
    let start = s.find("```json\n").map(|i| i + 8)
        .or_else(|| s.find("```\n").map(|i| i + 4))?;
    let end = s[start..].find("```").map(|i| start + i)?;
    Some(s[start..end].trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_response_json_object() {
        let r = parse_response(r#"{"name": "Alice", "age": 30}"#);
        assert_eq!(r["name"], JsonValue::String("Alice".into()));
    }

    #[test]
    fn parse_response_json_array() {
        let r = parse_response("[1, 2, 3]");
        assert!(r.is_array());
    }

    #[test]
    fn parse_response_json_number() {
        let r = parse_response("42");
        assert_eq!(r, JsonValue::Number(42.into()));
    }

    #[test]
    fn parse_response_json_bool() {
        let r = parse_response("true");
        assert_eq!(r, JsonValue::Bool(true));
    }

    #[test]
    fn parse_response_plain_string() {
        let r = parse_response("Hello world");
        assert_eq!(r, JsonValue::String("Hello world".into()));
    }

    #[test]
    fn parse_response_markdown_block() {
        let r = parse_response("Here is the result:\n```json\n{\"x\": 1}\n```\nDone.");
        assert_eq!(r["x"], JsonValue::Number(1.into()));
    }

    #[test]
    fn parse_response_trimmed() {
        let r = parse_response("  42  \n");
        assert_eq!(r, JsonValue::Number(42.into()));
    }
}
