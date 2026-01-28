//! HADL - Hierarchical Agent Dataflow Language
//!
//! A runtime system for executing agentic programs represented as directed graphs.

pub mod graph;
pub mod runtime;
pub mod dashboard;

pub use graph::{Edge, HadlGraph, State};
pub use runtime::{HadlRuntime, RuntimeError, RuntimeEvent, InputProvider, StdinInput};
pub use dashboard::{HadlDashboard, DashboardState, init_terminal, restore_terminal};
