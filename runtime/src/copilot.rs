//! Copilot SDK client wrapper for Pact runtime.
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
    Client, PermissionRequestResult, SessionConfig, SessionEventData,
    SystemMessageConfig, SystemMessageMode,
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

/// System prompt for the policy session. Keeps policy generation on an
/// isolated session so the policy JSON never leaks into the tool session's
/// conversation history (which would cause the LLM to self-enforce the policy
/// instead of letting Cedar handle authorization).
const POLICY_SYSTEM_PROMPT: &str = "\
You are a function executor inside a programming language runtime. \
Return ONLY valid JSON matching the PolicySpec format. No markdown, no explanation, no code fences.\n\n\
You MUST return a JSON object with this exact structure:\n\
- \"version\": \"1.0\"\n\
- \"policies\": array of policy objects\n\
- \"enforcement\": {\"mode\": \"strict\", \"fail_fast\": true, \"default_effect\": \"forbid\"}\n\n\
Each policy object MUST have:\n\
- \"id\": unique string identifier\n\
- \"effect\": \"permit\" or \"forbid\" (NEVER \"allow\" or \"deny\")\n\
- \"principal\": {\"type\": \"any\"} or {\"type\": \"role\", \"name\": \"<role_name>\"}\n\
- \"action\": ALWAYS {\"type\": \"any\"}\n\
- \"resource\": {\"type\": \"any\"}\n\
- \"conditions\": array (optional)\n\n\
CRITICAL RULES — follow these EXACTLY:\n\
1. action: ONLY use {\"type\": \"any\"}. NEVER use read_file, write_file, execute_tool, or any other type.\n\
2. principal: Create ONE separate policy per role. NEVER use any_of.\n\
3. file_matches pattern: Use a SIMPLE keyword substring like \"salary\" or \"unblind\". \
NEVER use glob paths like **/* or wildcards. The pattern is matched as a substring against the tool description text, NOT a file path.\n\
4. conditions: Use {\"type\": \"file_matches\", \"pattern\": \"keyword\"} directly. \
Only wrap in {\"type\": \"or\", \"conditions\": [...]} when matching multiple keywords.\n\n\
Complete example:\n\
{\"version\":\"1.0\",\"policies\":[\
{\"id\":\"permit-admin\",\"effect\":\"permit\",\"principal\":{\"type\":\"role\",\"name\":\"admin\"},\"action\":{\"type\":\"any\"},\"resource\":{\"type\":\"any\"}},\
{\"id\":\"permit-analyst\",\"effect\":\"permit\",\"principal\":{\"type\":\"role\",\"name\":\"analyst\"},\"action\":{\"type\":\"any\"},\"resource\":{\"type\":\"any\"}},\
{\"id\":\"forbid-analyst-salary\",\"effect\":\"forbid\",\"principal\":{\"type\":\"role\",\"name\":\"analyst\"},\"action\":{\"type\":\"any\"},\"resource\":{\"type\":\"any\"},\"conditions\":[{\"type\":\"or\",\"conditions\":[{\"type\":\"file_matches\",\"pattern\":\"salary\"},{\"type\":\"file_matches\",\"pattern\":\"financial\"}]}]}\
],\"enforcement\":{\"mode\":\"strict\",\"fail_fast\":true,\"default_effect\":\"forbid\"}}";

/// Wrapper around the Copilot SDK for tool and agent calls.
pub struct CopilotClient {
    client: Client,
    tool_session: Arc<copilot_sdk::Session>,
    agent_session: Arc<copilot_sdk::Session>,
    /// Isolated session for policy generation — keeps policy JSON out of the
    /// tool session's conversation history so the LLM doesn't self-enforce.
    /// No custom tools or callbacks — just a system prompt with PolicySpec format.
    policy_session: Arc<copilot_sdk::Session>,
    event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
    streaming: bool,
}

impl CopilotClient {
    /// Initialize the Copilot SDK client and create sessions.
    pub async fn init(
        event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
    ) -> Result<Self, String> {
        Self::init_full(event_tx, false, None).await
    }

    /// Initialize with an explicit model override.
    pub async fn init_with_model(
        event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
        model: Option<String>,
    ) -> Result<Self, String> {
        Self::init_full(event_tx, false, model).await
    }

    /// Initialize with explicit streaming mode.
    pub async fn init_with_streaming(
        event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
        streaming: bool,
    ) -> Result<Self, String> {
        Self::init_full(event_tx, streaming, None).await
    }

    /// Full initialization with all options.
    async fn init_full(
        event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
        streaming: bool,
        model: Option<String>,
    ) -> Result<Self, String> {
        let client = Client::builder()
            .use_stdio(true)
            .allow_all_tools(true)
            .build()
            .map_err(|e| e.to_string())?;

        client
            .start()
            .await
            .map_err(|e| e.to_string())?;

        // Built-in CLI tools the tool/agent sessions are allowed to use.
        let builtin_tools: Vec<String> = ["Read", "Bash", "Glob", "Grep"]
            .iter().map(|s| s.to_string()).collect();

        // --- Tool session (general purpose) ---
        // Uses Append mode so the CLI's default tool instructions remain intact;
        // our prompt is added as extra guidance.  `available_tools` + bypassed
        // permissions let the CLI agent actually read files, run commands, etc.
        let tool_config = SessionConfig {
            model: model.clone(),
            system_message: Some(SystemMessageConfig {
                mode: Some(SystemMessageMode::Append),
                content: Some(TOOL_SYSTEM_PROMPT.to_string()),
            }),
            available_tools: Some(builtin_tools.clone()),
            request_permission: Some(false),
            ..Default::default()
        };

        // --- Agent session ---
        let agent_config = SessionConfig {
            model: model.clone(),
            system_message: Some(SystemMessageConfig {
                mode: Some(SystemMessageMode::Append),
                content: Some(AGENT_SYSTEM_PROMPT.to_string()),
            }),
            available_tools: Some(builtin_tools),
            request_permission: Some(false),
            ..Default::default()
        };

        // --- Policy session (isolated context — only generates JSON, no file I/O) ---
        // Uses Replace mode so policy JSON never leaks into tool session history.
        let policy_config = SessionConfig {
            model,
            system_message: Some(SystemMessageConfig {
                mode: Some(SystemMessageMode::Replace),
                content: Some(POLICY_SYSTEM_PROMPT.to_string()),
            }),
            ..Default::default()
        };

        let tool_session = client
            .create_session(tool_config)
            .await
            .map_err(|e| e.to_string())?;

        let agent_session = client
            .create_session(agent_config)
            .await
            .map_err(|e| e.to_string())?;

        let policy_session = client
            .create_session(policy_config)
            .await
            .map_err(|e| e.to_string())?;

        // Auto-approve all permission requests so the Copilot CLI can use
        // its built-in tools (Read, Bash, etc.) to fulfil tool call prompts.
        // Without this the default handler denies everything and the session
        // gets stuck waiting for permission.
        tool_session.register_permission_handler(|_| PermissionRequestResult::approved()).await;
        agent_session.register_permission_handler(|_| PermissionRequestResult::approved()).await;
        policy_session.register_permission_handler(|_| PermissionRequestResult::approved()).await;

        Ok(Self {
            client,
            tool_session,
            agent_session,
            policy_session,
            event_tx,
            streaming,
        })
    }


    /// Send a prompt and collect the response (streaming mode — emits events).
    ///
    /// In ACP mode, `session/prompt` blocks until the turn is done.  We use
    /// `send_and_collect` under the hood and also emit runtime events from a
    /// separate subscription.
    ///
    /// NOTE: streaming mode is currently unused in Pact (streaming is always
    /// false), so this is a best-effort implementation.
    async fn send_streaming(
        &self,
        session: &copilot_sdk::Session,
        prompt: &str,
    ) -> Result<String, String> {
        // In ACP mode, we just delegate to send_and_collect which handles the
        // concurrent subscribe-then-send pattern internally.  Streaming events
        // are emitted from a parallel subscription.
        let mut events = session.subscribe();

        // Collect content via send_and_collect (handles ACP concurrency).
        let timeout = std::time::Duration::from_secs(300);
        let content_future = session.send_and_collect(prompt, Some(timeout));

        // Process events concurrently for streaming output.
        let event_tx = self.event_tx.clone();
        let event_handle = tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) => match &event.data {
                        SessionEventData::AssistantReasoningDelta(delta) => {
                            if let Some(tx) = &event_tx {
                                let _ = tx.send(RuntimeEvent::ReasoningDelta(delta.delta_content.clone()));
                            }
                        }
                        SessionEventData::AssistantReasoning(reasoning) => {
                            if let Some(tx) = &event_tx {
                                let _ = tx.send(RuntimeEvent::Reasoning(reasoning.content.clone()));
                            }
                        }
                        SessionEventData::AssistantMessageDelta(delta) => {
                            if let Some(tx) = &event_tx {
                                let _ = tx.send(RuntimeEvent::AssistantDelta(delta.delta_content.clone()));
                            }
                        }
                        _ => {}
                    },
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                }
            }
        });

        let result = content_future.await.map_err(|e| e.to_string());

        // Stop the event listener.
        event_handle.abort();

        result
    }

    /// Send a prompt and collect the response (headless mode — simple).
    async fn send_headless(
        &self,
        session: &copilot_sdk::Session,
        prompt: &str,
    ) -> Result<String, String> {
        session
            .send_and_collect(prompt, Some(std::time::Duration::from_secs(300)))
            .await
            .map_err(|e| e.to_string())
    }

    /// Send a prompt to a session, choosing streaming or headless mode.
    async fn send(
        &self,
        session: &copilot_sdk::Session,
        prompt: &str,
    ) -> Result<String, String> {
        if self.streaming {
            self.send_streaming(session, prompt).await
        } else {
            self.send_headless(session, prompt).await
        }
    }

    /// Execute a tool call: send the description as a prompt and parse the response.
    pub async fn tool_call(&self, description: &str) -> Result<JsonValue, String> {
        let response = self.send(&self.tool_session, description).await?;
        Ok(parse_response(&response))
    }

    /// Execute a tool call with a JSON schema constraint (Policy generation).
    ///
    /// Uses an isolated policy session so the policy JSON never enters the
    /// tool session's conversation history. The policy session has a system
    /// prompt with the PolicySpec format and a concrete example — no custom
    /// tools or callbacks, just prompt-in / JSON-out like regular tool calls.
    pub async fn tool_call_with_schema(
        &self,
        description: &str,
        schema: &JsonValue,
    ) -> Result<JsonValue, String> {
        let schema_str = serde_json::to_string_pretty(schema).unwrap_or_default();
        let augmented = format!(
            "{}\n\nJSON Schema for the expected output:\n{}",
            description, schema_str
        );
        let response = self.send(&self.policy_session, &augmented).await?;
        Ok(parse_response(&response))
    }

    /// Execute an agent call: send the instruction as a prompt and return the response.
    pub async fn agent_call(&self, instruction: &str) -> Result<JsonValue, String> {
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
