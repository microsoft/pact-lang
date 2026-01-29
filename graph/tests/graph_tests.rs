//! Graph structure tests.

use graph::{Edge, HadlGraph, SchemaType, State};
use std::collections::HashMap;

mod graph_construction {
    use super::*;

    #[test]
    fn empty_graph() {
        let graph = HadlGraph::new();
        assert_eq!(graph.inner().node_count(), 0);
        assert_eq!(graph.inner().edge_count(), 0);
        assert!(graph.start_node().is_none());
    }

    #[test]
    fn add_user_state() {
        let mut graph = HadlGraph::new();
        let node = graph.add_user("Enter name", SchemaType::string());
        
        let state = graph.get_state(node);
        assert!(state.is_some());
        assert!(matches!(state.unwrap(), State::User { .. }));
    }

    #[test]
    fn add_tool_state() {
        let mut graph = HadlGraph::new();
        let node = graph.add_tool("Fetch data", SchemaType::object(HashMap::new()));
        
        let state = graph.get_state(node);
        assert!(state.is_some());
        assert!(matches!(state.unwrap(), State::Tool { .. }));
    }

    #[test]
    fn connect_nodes() {
        let mut graph = HadlGraph::new();
        let n1 = graph.add_user("Start", SchemaType::string());
        let n2 = graph.add_user("End", SchemaType::string());
        
        graph.connect(n1, n2, Edge::Ok);
        
        assert!(graph.follow_edge(n1, Edge::Ok).is_some());
        assert_eq!(graph.follow_edge(n1, Edge::Ok), Some(n2));
    }

    #[test]
    fn multiple_edges() {
        let mut graph = HadlGraph::new();
        let choice = graph.add_user("Choose", SchemaType::Boolean);
        let yes = graph.add_user("Yes path", SchemaType::string());
        let no = graph.add_user("No path", SchemaType::string());
        
        graph.connect(choice, yes, Edge::Ok);
        graph.connect(choice, no, Edge::Err);
        
        assert_eq!(graph.follow_edge(choice, Edge::Ok), Some(yes));
        assert_eq!(graph.follow_edge(choice, Edge::Err), Some(no));
    }
}

mod start_node {
    use super::*;

    #[test]
    fn first_added_is_start() {
        let mut graph = HadlGraph::new();
        let first = graph.add_user("First", SchemaType::string());
        let _second = graph.add_user("Second", SchemaType::string());
        
        assert_eq!(graph.start_node(), Some(first));
    }

    #[test]
    fn node_with_no_incoming_edges() {
        let mut graph = HadlGraph::new();
        let n1 = graph.add_user("N1", SchemaType::string());
        let n2 = graph.add_user("N2", SchemaType::string());
        let n3 = graph.add_user("N3", SchemaType::string());
        
        graph.connect(n1, n2, Edge::Ok);
        graph.connect(n2, n3, Edge::Ok);
        
        // n1 has no incoming edges, so it's the start
        assert_eq!(graph.start_node(), Some(n1));
    }
}

mod edge_following {
    use super::*;

    #[test]
    fn follow_ok_edge() {
        let mut graph = HadlGraph::new();
        let a = graph.add_user("A", SchemaType::string());
        let b = graph.add_user("B", SchemaType::string());
        
        graph.connect(a, b, Edge::Ok);
        
        assert_eq!(graph.follow_edge(a, Edge::Ok), Some(b));
    }

    #[test]
    fn follow_err_edge() {
        let mut graph = HadlGraph::new();
        let a = graph.add_user("A", SchemaType::string());
        let err = graph.add_user("Error handler", SchemaType::string());
        
        graph.connect(a, err, Edge::Err);
        
        assert_eq!(graph.follow_edge(a, Edge::Err), Some(err));
    }

    #[test]
    fn follow_missing_edge() {
        let mut graph = HadlGraph::new();
        let a = graph.add_user("A", SchemaType::string());
        let _b = graph.add_user("B", SchemaType::string());
        // No connection
        
        assert!(graph.follow_edge(a, Edge::Ok).is_none());
        assert!(graph.follow_edge(a, Edge::Err).is_none());
    }

    #[test]
    fn terminal_node() {
        let mut graph = HadlGraph::new();
        let start = graph.add_user("Start", SchemaType::string());
        let end = graph.add_user("End", SchemaType::string());
        
        graph.connect(start, end, Edge::Ok);
        
        // end has no outgoing edges
        assert!(graph.follow_edge(end, Edge::Ok).is_none());
    }
}

mod complex_graphs {
    use super::*;

    #[test]
    fn linear_chain() {
        let mut graph = HadlGraph::new();
        let nodes: Vec<_> = (0..5)
            .map(|i| graph.add_user(&format!("Step {}", i), SchemaType::string()))
            .collect();
        
        for i in 0..4 {
            graph.connect(nodes[i], nodes[i + 1], Edge::Ok);
        }
        
        assert_eq!(graph.inner().node_count(), 5);
        assert_eq!(graph.inner().edge_count(), 4);
        assert_eq!(graph.start_node(), Some(nodes[0]));
    }

    #[test]
    fn diamond_pattern() {
        let mut graph = HadlGraph::new();
        let start = graph.add_user("Start", SchemaType::Boolean);
        let left = graph.add_user("Left", SchemaType::string());
        let right = graph.add_user("Right", SchemaType::string());
        let end = graph.add_user("End", SchemaType::string());
        
        graph.connect(start, left, Edge::Ok);
        graph.connect(start, right, Edge::Err);
        graph.connect(left, end, Edge::Ok);
        graph.connect(right, end, Edge::Ok);
        
        assert_eq!(graph.inner().node_count(), 4);
        assert_eq!(graph.inner().edge_count(), 4);
    }

    #[test]
    fn mixed_state_types() {
        let mut graph = HadlGraph::new();
        let user = graph.add_user("Get input", SchemaType::string());
        let tool = graph.add_tool("Process", SchemaType::object(HashMap::new()));
        let result = graph.add_user("Confirm", SchemaType::Boolean);
        
        graph.connect(user, tool, Edge::Ok);
        graph.connect(tool, result, Edge::Ok);
        
        assert!(matches!(graph.get_state(user).unwrap(), State::User { .. }));
        assert!(matches!(graph.get_state(tool).unwrap(), State::Tool { .. }));
        assert!(matches!(graph.get_state(result).unwrap(), State::User { .. }));
    }
}

mod serialization {
    use super::*;
    use types::HasSchema;

    #[test]
    fn serialize_empty_graph() {
        let graph = HadlGraph::new();
        let json = serde_json::to_value(&graph).unwrap();
        
        assert!(json["starting_state"].is_null());
        assert!(json["states"].is_array());
        assert!(json["edges"].is_array());
        assert_eq!(json["states"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn serialize_simple_graph() {
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Hello", SchemaType::string());
        let s2 = graph.add_tool("Process", SchemaType::Boolean);
        graph.connect(s1, s2, Edge::Ok);
        
        let json = serde_json::to_value(&graph).unwrap();
        
        assert_eq!(json["starting_state"], 0);
        assert_eq!(json["states"].as_array().unwrap().len(), 2);
        assert_eq!(json["edges"].as_array().unwrap().len(), 1);
        
        // Check state has id
        assert_eq!(json["states"][0]["id"], 0);
        assert_eq!(json["states"][1]["id"], 1);
        
        // Check edge references
        assert_eq!(json["edges"][0]["from"], 0);
        assert_eq!(json["edges"][0]["to"], 1);
        assert_eq!(json["edges"][0]["edge"], "ok");
    }

    #[test]
    fn roundtrip_simple_graph() {
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Enter name", SchemaType::string());
        let s2 = graph.add_tool("Greet", SchemaType::string());
        graph.connect(s1, s2, Edge::Ok);
        
        let json = serde_json::to_string(&graph).unwrap();
        let restored: HadlGraph = serde_json::from_str(&json).unwrap();
        
        assert_eq!(restored.node_count(), 2);
        assert_eq!(restored.edge_count(), 1);
        assert!(restored.start_node().is_some());
    }

    #[test]
    fn roundtrip_complex_graph() {
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Question", SchemaType::Boolean);
        let s2 = graph.add_tool("Process true", SchemaType::string());
        let s3 = graph.add_tool("Process false", SchemaType::string());
        let s4 = graph.add_user("Done", SchemaType::string());
        
        graph.connect(s1, s2, Edge::Ok);
        graph.connect(s1, s3, Edge::Err);
        graph.connect(s2, s4, Edge::Ok);
        graph.connect(s3, s4, Edge::Ok);
        
        let json = serde_json::to_string(&graph).unwrap();
        let restored: HadlGraph = serde_json::from_str(&json).unwrap();
        
        assert_eq!(restored.node_count(), 4);
        assert_eq!(restored.edge_count(), 4);
    }

    #[test]
    fn has_schema_infer() {
        let graph = HadlGraph::new();
        let schema = graph.infer().unwrap();
        
        // Should return the graph meta-schema (an Object)
        assert!(matches!(schema, SchemaType::Object { .. }));
    }

    #[test]
    fn has_schema_validate() {
        let mut graph = HadlGraph::new();
        graph.add_user("Test", SchemaType::string());
        
        let schema = graph::graph_meta_schema();
        assert!(graph.validate(&schema).is_ok());
    }
}
