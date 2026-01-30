//! Graph structure tests.

use graph::{Arg, Edge, EdgeKind, HadlGraph, SchemaType, State};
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
        let node = graph.add_user("Enter name", vec![], SchemaType::string());
        
        let state = graph.get_state(node);
        assert!(state.is_some());
        assert!(matches!(state.unwrap(), State::User { .. }));
    }

    #[test]
    fn add_tool_state() {
        let mut graph = HadlGraph::new();
        let node = graph.add_tool(
            "Fetch data",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::object(HashMap::new()),
        );
        
        let state = graph.get_state(node);
        assert!(state.is_some());
        assert!(matches!(state.unwrap(), State::Tool { .. }));
    }

    #[test]
    fn connect_nodes() {
        let mut graph = HadlGraph::new();
        let n1 = graph.add_user("Start", vec![], SchemaType::string());
        let n2 = graph.add_user(
            "End",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(n1, n2, Edge::ok("input"));
        
        assert!(graph.follow_edge(n1, EdgeKind::Ok).is_some());
        assert_eq!(graph.follow_edge(n1, EdgeKind::Ok), Some(n2));
    }

    #[test]
    fn multiple_edges() {
        let mut graph = HadlGraph::new();
        let choice = graph.add_user("Choose", vec![], SchemaType::Boolean);
        let yes = graph.add_user(
            "Yes path",
            vec![Arg::new("result", SchemaType::Boolean)],
            SchemaType::string(),
        );
        let no = graph.add_user(
            "No path",
            vec![Arg::new("error", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(choice, yes, Edge::ok("result"));
        graph.connect(choice, no, Edge::err("error"));
        
        assert_eq!(graph.follow_edge(choice, EdgeKind::Ok), Some(yes));
        assert_eq!(graph.follow_edge(choice, EdgeKind::Err), Some(no));
    }
}

mod start_node {
    use super::*;

    #[test]
    fn first_added_is_start() {
        let mut graph = HadlGraph::new();
        let first = graph.add_user("First", vec![], SchemaType::string());
        let _second = graph.add_user(
            "Second",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        
        assert_eq!(graph.start_node(), Some(first));
    }

    #[test]
    fn node_with_no_incoming_edges() {
        let mut graph = HadlGraph::new();
        let n1 = graph.add_user("N1", vec![], SchemaType::string());
        let n2 = graph.add_user(
            "N2",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        let n3 = graph.add_user(
            "N3",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(n1, n2, Edge::ok("input"));
        graph.connect(n2, n3, Edge::ok("input"));
        
        // n1 has no incoming edges, so it's the start
        assert_eq!(graph.start_node(), Some(n1));
    }
}

mod edge_following {
    use super::*;

    #[test]
    fn follow_ok_edge() {
        let mut graph = HadlGraph::new();
        let a = graph.add_user("A", vec![], SchemaType::string());
        let b = graph.add_user(
            "B",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(a, b, Edge::ok("input"));
        
        assert_eq!(graph.follow_edge(a, EdgeKind::Ok), Some(b));
    }

    #[test]
    fn follow_err_edge() {
        let mut graph = HadlGraph::new();
        let a = graph.add_user("A", vec![], SchemaType::string());
        let err = graph.add_user(
            "Error handler",
            vec![Arg::new("error", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(a, err, Edge::err("error"));
        
        assert_eq!(graph.follow_edge(a, EdgeKind::Err), Some(err));
    }

    #[test]
    fn follow_missing_edge() {
        let mut graph = HadlGraph::new();
        let a = graph.add_user("A", vec![], SchemaType::string());
        let _b = graph.add_user("B", vec![], SchemaType::string());
        // No connection
        
        assert!(graph.follow_edge(a, EdgeKind::Ok).is_none());
        assert!(graph.follow_edge(a, EdgeKind::Err).is_none());
    }

    #[test]
    fn terminal_node() {
        let mut graph = HadlGraph::new();
        let start = graph.add_user("Start", vec![], SchemaType::string());
        let end = graph.add_user(
            "End",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(start, end, Edge::ok("input"));
        
        // end has no outgoing edges
        assert!(graph.follow_edge(end, EdgeKind::Ok).is_none());
    }
}

mod complex_graphs {
    use super::*;

    #[test]
    fn linear_chain() {
        let mut graph = HadlGraph::new();
        let nodes: Vec<_> = (0..5)
            .map(|i| {
                if i == 0 {
                    graph.add_user(&format!("Step {}", i), vec![], SchemaType::string())
                } else {
                    graph.add_user(
                        &format!("Step {}", i),
                        vec![Arg::new("input", SchemaType::string())],
                        SchemaType::string(),
                    )
                }
            })
            .collect();
        
        for i in 0..4 {
            graph.connect(nodes[i], nodes[i + 1], Edge::ok("input"));
        }
        
        assert_eq!(graph.inner().node_count(), 5);
        assert_eq!(graph.inner().edge_count(), 4);
        assert_eq!(graph.start_node(), Some(nodes[0]));
    }

    #[test]
    fn diamond_pattern() {
        let mut graph = HadlGraph::new();
        let start = graph.add_user("Start", vec![], SchemaType::Boolean);
        let left = graph.add_user(
            "Left",
            vec![Arg::new("result", SchemaType::Boolean)],
            SchemaType::string(),
        );
        let right = graph.add_user(
            "Right",
            vec![Arg::new("error", SchemaType::string())],
            SchemaType::string(),
        );
        let end = graph.add_user(
            "End",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(start, left, Edge::ok("result"));
        graph.connect(start, right, Edge::err("error"));
        graph.connect(left, end, Edge::ok("input"));
        graph.connect(right, end, Edge::ok("input"));
        
        assert_eq!(graph.inner().node_count(), 4);
        assert_eq!(graph.inner().edge_count(), 4);
    }

    #[test]
    fn mixed_state_types() {
        let mut graph = HadlGraph::new();
        let user = graph.add_user("Get input", vec![], SchemaType::string());
        let tool = graph.add_tool(
            "Process",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::object(HashMap::new()),
        );
        let result = graph.add_user(
            "Confirm",
            vec![Arg::new("data", SchemaType::object(HashMap::new()))],
            SchemaType::Boolean,
        );
        
        graph.connect(user, tool, Edge::ok("input"));
        graph.connect(tool, result, Edge::ok("data"));
        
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
        let s1 = graph.add_user("Hello", vec![], SchemaType::string());
        let s2 = graph.add_tool(
            "Process",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::Boolean,
        );
        graph.connect(s1, s2, Edge::ok("input"));
        
        let json = serde_json::to_value(&graph).unwrap();
        
        assert_eq!(json["starting_state"], 0);
        assert_eq!(json["states"].as_array().unwrap().len(), 2);
        assert_eq!(json["edges"].as_array().unwrap().len(), 1);
        
        // Check state has id
        assert_eq!(json["states"][0]["id"], 0);
        assert_eq!(json["states"][1]["id"], 1);
        
        // Check edge references with binding
        assert_eq!(json["edges"][0]["from"], 0);
        assert_eq!(json["edges"][0]["to"], 1);
        assert_eq!(json["edges"][0]["edge"], "ok");
        assert_eq!(json["edges"][0]["binding"], "input");
    }

    #[test]
    fn roundtrip_simple_graph() {
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Enter name", vec![], SchemaType::string());
        let s2 = graph.add_tool(
            "Greet",
            vec![Arg::new("name", SchemaType::string())],
            SchemaType::string(),
        );
        graph.connect(s1, s2, Edge::ok("name"));
        
        let json = serde_json::to_string(&graph).unwrap();
        let restored: HadlGraph = serde_json::from_str(&json).unwrap();
        
        assert_eq!(restored.node_count(), 2);
        assert_eq!(restored.edge_count(), 1);
        assert!(restored.start_node().is_some());
    }

    #[test]
    fn roundtrip_complex_graph() {
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Question", vec![], SchemaType::Boolean);
        let s2 = graph.add_tool(
            "Process true",
            vec![Arg::new("result", SchemaType::Boolean)],
            SchemaType::string(),
        );
        let s3 = graph.add_tool(
            "Process false",
            vec![Arg::new("error", SchemaType::string())],
            SchemaType::string(),
        );
        let s4 = graph.add_user(
            "Done",
            vec![Arg::new("output", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(s1, s2, Edge::ok("result"));
        graph.connect(s1, s3, Edge::err("error"));
        graph.connect(s2, s4, Edge::ok("output"));
        graph.connect(s3, s4, Edge::ok("output"));
        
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
        graph.add_user("Test", vec![], SchemaType::string());
        
        let schema = graph::graph_meta_schema();
        assert!(graph.validate(&schema).is_ok());
    }
}
