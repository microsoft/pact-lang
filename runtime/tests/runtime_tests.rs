//! Runtime unit tests for input parsing and validation.

mod mocks;

use graph::{Arg, Edge, EdgeKind, HadlGraph, SchemaType};
use mocks::MockInputProvider;
use runtime::HadlRuntime;

#[test]
fn runtime_creation() {
    let graph = HadlGraph::new();
    let runtime = HadlRuntime::new(graph);
    assert!(runtime.current_node().is_none());
}

#[test]
fn start_node_detection() {
    let mut graph = HadlGraph::new();
    let s1 = graph.add_user("First prompt", vec![], SchemaType::string());
    let s2 = graph.add_user(
        "Second prompt",
        vec![Arg::new("input", SchemaType::string())],
        SchemaType::string(),
    );
    graph.connect(s1, s2, Edge::ok("input"));

    let runtime = HadlRuntime::new(graph);
    assert_eq!(runtime.graph().start_node(), Some(s1));
}

#[test]
fn graph_access() {
    let mut graph = HadlGraph::new();
    let node = graph.add_user("Test", vec![], SchemaType::Boolean);
    
    let runtime = HadlRuntime::new(graph);
    assert!(runtime.graph().get_state(node).is_some());
}

#[test]
fn event_subscription() {
    let graph = HadlGraph::new();
    let mut runtime = HadlRuntime::new(graph);
    
    let _rx = runtime.subscribe();
    // Event channel should be set up
}

#[test]
fn mock_input_provider_works() {
    let mock = MockInputProvider::new(vec!["first", "second", "third"]);
    
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        use runtime::InputProvider;
        
        assert_eq!(mock.prompt("").await.unwrap(), "first");
        assert_eq!(mock.prompt("").await.unwrap(), "second");
        assert_eq!(mock.prompt("").await.unwrap(), "third");
        assert!(mock.is_exhausted());
        assert!(mock.prompt("").await.is_err());
    });
}

#[test]
fn mock_input_empty() {
    let mock = MockInputProvider::empty();
    
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        use runtime::InputProvider;
        
        let result = mock.prompt("anything").await;
        assert!(result.is_err());
    });
}

mod stateful_error {
    use runtime::{RuntimeError, StatefulError};

    #[test]
    fn wraps_error_with_state() {
        let inner = RuntimeError::Input("test".to_string());
        let error = StatefulError::new(inner, Some(5));
        
        assert_eq!(error.state(), Some(5));
    }

    #[test]
    fn access_inner_error() {
        let inner = RuntimeError::InvalidNode;
        let error = StatefulError::new(inner, None);
        
        assert!(matches!(error.inner(), RuntimeError::InvalidNode));
        assert_eq!(error.state(), None);
    }

    #[test]
    fn error_display() {
        let inner = RuntimeError::NoStartNode;
        let error = StatefulError::new(inner, Some(3));
        
        // Display should include the inner error message
        let display = format!("{}", error);
        assert!(display.contains("start node"));
    }
}

mod graph_structures {
    use super::*;

    #[test]
    fn single_node_graph() {
        let mut graph = HadlGraph::new();
        let _node = graph.add_user("Only node", vec![], SchemaType::string());
        
        let runtime = HadlRuntime::new(graph);
        assert!(runtime.graph().start_node().is_some());
    }

    #[test]
    fn linear_graph() {
        let mut graph = HadlGraph::new();
        let n1 = graph.add_user("Step 1", vec![], SchemaType::string());
        let n2 = graph.add_user(
            "Step 2",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        let n3 = graph.add_user(
            "Step 3",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(n1, n2, Edge::ok("input"));
        graph.connect(n2, n3, Edge::ok("input"));
        
        let runtime = HadlRuntime::new(graph);
        assert_eq!(runtime.graph().start_node(), Some(n1));
    }

    #[test]
    fn branching_graph() {
        let mut graph = HadlGraph::new();
        let choice = graph.add_user("Yes or no?", vec![], SchemaType::Boolean);
        let yes = graph.add_user(
            "You chose yes",
            vec![Arg::new("result", SchemaType::Boolean)],
            SchemaType::string(),
        );
        let no = graph.add_user(
            "You chose no",
            vec![Arg::new("error", SchemaType::string())],
            SchemaType::string(),
        );
        
        graph.connect(choice, yes, Edge::ok("result"));
        graph.connect(choice, no, Edge::err("error"));
        
        let runtime = HadlRuntime::new(graph);
        assert!(runtime.graph().follow_edge(choice, EdgeKind::Ok).is_some());
        assert!(runtime.graph().follow_edge(choice, EdgeKind::Err).is_some());
    }
}
