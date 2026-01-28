//! Graph data structures for HADL programs.

use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use serde_json::Value as JsonValue;

/// A node state in the HADL graph.
#[derive(Debug, Clone)]
pub enum State {
    /// Prompts the user for input and validates against a JSON schema.
    User {
        prompt: String,
        schema: JsonValue,
    },
    /// Invokes a tool via Copilot SDK with the given description and schema.
    Tool {
        description: String,
        schema: JsonValue,
    },
}

/// Edge types representing execution outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// Success path - continue to next state.
    Ok,
    /// Error/rejection path - typically leads to recovery or retry.
    Err,
}

/// A directed graph representing a HADL program.
#[derive(Debug)]
pub struct HadlGraph {
    inner: DiGraph<State, Edge>,
}

impl HadlGraph {
    /// Creates a new empty HADL graph.
    pub fn new() -> Self {
        Self {
            inner: DiGraph::new(),
        }
    }

    /// Adds a User state node that prompts for input matching the given schema.
    pub fn add_user(&mut self, prompt: impl Into<String>, schema: JsonValue) -> NodeIndex {
        self.inner.add_node(State::User {
            prompt: prompt.into(),
            schema,
        })
    }

    /// Adds a Tool state node that invokes a tool with the given description and schema.
    pub fn add_tool(&mut self, description: impl Into<String>, schema: JsonValue) -> NodeIndex {
        self.inner.add_node(State::Tool {
            description: description.into(),
            schema,
        })
    }

    /// Connects two nodes with the specified edge type.
    pub fn connect(&mut self, from: NodeIndex, to: NodeIndex, edge: Edge) {
        self.inner.add_edge(from, to, edge);
    }

    /// Returns the underlying petgraph for traversal.
    pub fn inner(&self) -> &DiGraph<State, Edge> {
        &self.inner
    }

    /// Finds the start node (node with no incoming edges).
    pub fn start_node(&self) -> Option<NodeIndex> {
        use petgraph::Direction;
        self.inner
            .node_indices()
            .find(|&n| self.inner.edges_directed(n, Direction::Incoming).count() == 0)
    }

    /// Returns the state at the given node index.
    pub fn get_state(&self, node: NodeIndex) -> Option<&State> {
        self.inner.node_weight(node)
    }

    /// Finds the next node following the specified edge type from the given node.
    pub fn follow_edge(&self, from: NodeIndex, edge_type: Edge) -> Option<NodeIndex> {
        self.inner
            .edges(from)
            .find(|e| *e.weight() == edge_type)
            .map(|e| e.target())
    }

    /// Checks if a node is an end node (no outgoing edges).
    pub fn is_end_node(&self, node: NodeIndex) -> bool {
        self.inner.edges(node).count() == 0
    }

    /// Returns the number of nodes in the graph.
    pub fn node_count(&self) -> usize {
        self.inner.node_count()
    }

    /// Returns the number of edges in the graph.
    pub fn edge_count(&self) -> usize {
        self.inner.edge_count()
    }
}

impl Default for HadlGraph {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_example_graph() {
        // Build the example graph from the plan:
        // State 1 (User) -> State 2 (Tool) -> State 3 (User)
        //                          ^                |
        //                          |_____err________|
        
        let mut graph = HadlGraph::new();

        let s1 = graph.add_user(
            "What data schema are we building today?",
            json!({"type": "string"}),
        );
        let s2 = graph.add_tool(
            "Create a schema for the user's prompt",
            json!({"type": "object"}),
        );
        let s3 = graph.add_user(
            "Does this look ok?",
            json!({"type": "boolean"}),
        );

        graph.connect(s1, s2, Edge::Ok);
        graph.connect(s2, s3, Edge::Ok);
        graph.connect(s3, s2, Edge::Err); // loop back on rejection

        // Verify structure
        assert_eq!(graph.node_count(), 3);
        assert_eq!(graph.edge_count(), 3);

        // Verify start node
        assert_eq!(graph.start_node(), Some(s1));

        // Verify traversal
        assert_eq!(graph.follow_edge(s1, Edge::Ok), Some(s2));
        assert_eq!(graph.follow_edge(s2, Edge::Ok), Some(s3));
        assert_eq!(graph.follow_edge(s3, Edge::Err), Some(s2));

        // Verify end nodes (s3 has an outgoing Err edge, so it's not an end node when following Ok)
        assert!(!graph.is_end_node(s1));
        assert!(!graph.is_end_node(s2));
        assert!(!graph.is_end_node(s3)); // has err edge out

        // Verify state types
        assert!(matches!(graph.get_state(s1), Some(State::User { .. })));
        assert!(matches!(graph.get_state(s2), Some(State::Tool { .. })));
        assert!(matches!(graph.get_state(s3), Some(State::User { .. })));
    }
}
