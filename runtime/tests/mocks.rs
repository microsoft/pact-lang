//! Mock implementations for runtime testing.

use async_trait::async_trait;
use graph::Edge;
use runtime::{InputProvider, RuntimeError};
use std::sync::Mutex;
use types::Value;

/// Mock input provider with scripted responses.
pub struct MockInputProvider {
    responses: Mutex<Vec<String>>,
}

impl MockInputProvider {
    /// Create a mock with scripted responses (given in order they'll be returned).
    pub fn new(responses: Vec<&str>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().map(String::from).rev().collect()),
        }
    }

    /// Create an empty mock that will error on any prompt.
    pub fn empty() -> Self {
        Self::new(vec![])
    }

    /// Check if all responses have been consumed.
    pub fn is_exhausted(&self) -> bool {
        self.responses.lock().unwrap().is_empty()
    }
}

#[async_trait]
impl InputProvider for MockInputProvider {
    async fn prompt(&self, _message: &str) -> Result<String, RuntimeError> {
        self.responses
            .lock()
            .unwrap()
            .pop()
            .ok_or_else(|| RuntimeError::Input("No more mock responses".to_string()))
    }
}

/// Recorded events from runtime execution.
#[derive(Debug, Clone)]
pub struct ExecutionRecord {
    pub prompts_received: Vec<String>,
    pub values_returned: Vec<Value>,
    pub edges_followed: Vec<Edge>,
}

impl ExecutionRecord {
    pub fn new() -> Self {
        Self {
            prompts_received: Vec::new(),
            values_returned: Vec::new(),
            edges_followed: Vec::new(),
        }
    }
}

impl Default for ExecutionRecord {
    fn default() -> Self {
        Self::new()
    }
}
