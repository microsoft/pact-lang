//! Event types for HADL runtime and dashboard communication.

use crate::value::Value;

/// Trait for events that can be handled by the dashboard.
pub trait Event: Send + Clone + std::fmt::Debug {}

/// Events emitted during runtime execution.
#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    /// Runtime started execution.
    Started,
    /// Entered a workflow.
    WorkflowEntered(String),
    /// About to evaluate an expression at a source location.
    /// (start_byte, end_byte, description)
    ExprStarted { start: usize, end: usize, description: String },
    /// Evaluating an expression (short description).
    ExprEvaluating(String),
    /// Waiting for user input with the given prompt.
    UserPrompt(String),
    /// User provided input.
    UserInput(Value),
    /// Program output to the user (non-blocking print).
    Say(String),
    /// Tool is being executed.
    ToolExecuting(String),
    /// Tool execution completed.
    ToolComplete(Value),
    /// Reasoning/thinking text from Copilot (streaming delta).
    ReasoningDelta(String),
    /// Complete reasoning block.
    Reasoning(String),
    /// Assistant message delta (streaming).
    AssistantDelta(String),
    /// Execution completed successfully.
    Completed(Value),
    /// A gradual policy was compiled and installed at runtime.
    PolicyInstalled(String),
    /// Execution encountered an error.
    Error(String),
}

impl Event for RuntimeEvent {}
