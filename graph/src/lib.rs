//! Graph data structures for HADL programs.

use std::collections::HashMap;

use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

// Re-export from types for backward compatibility
pub use types::{Arg, Edge, EdgeKind, SchemaType, State};
use types::{HasSchema, InferenceError, ValidationError};

/// A directed graph representing a HADL program.
#[derive(Debug)]
pub struct HadlGraph {
    inner: DiGraph<State, Edge>,
}

impl Serialize for HadlGraph {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut s = serializer.serialize_struct("HadlGraph", 3)?;
        
        // Compute starting_state (node with no incoming edges)
        let starting_state = self.start_node().map(|n| n.index());
        s.serialize_field("starting_state", &starting_state)?;
        
        // Serialize states with their node index as id
        let states: Vec<StateRepr> = self.inner.node_indices()
            .map(|n| StateRepr {
                id: n.index(),
                state: self.inner[n].clone(),
            })
            .collect();
        s.serialize_field("states", &states)?;
        
        // Serialize edges as {from, to, edge}
        let edges: Vec<EdgeRepr> = self.inner.edge_references()
            .map(|e| EdgeRepr {
                from: e.source().index(),
                to: e.target().index(),
                edge: e.weight().clone(),
            })
            .collect();
        s.serialize_field("edges", &edges)?;
        
        s.end()
    }
}

impl<'de> Deserialize<'de> for HadlGraph {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "snake_case")]
        enum Field { StartingState, States, Edges }

        struct HadlGraphVisitor;

        impl<'de> Visitor<'de> for HadlGraphVisitor {
            type Value = HadlGraph;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a HadlGraph object with states and edges")
            }

            fn visit_map<V>(self, mut map: V) -> Result<HadlGraph, V::Error>
            where
                V: MapAccess<'de>,
            {
                let mut starting_state: Option<Option<usize>> = None;
                let mut states: Option<Vec<StateRepr>> = None;
                let mut edges: Option<Vec<EdgeRepr>> = None;

                while let Some(key) = map.next_key()? {
                    match key {
                        Field::StartingState => {
                            if starting_state.is_some() {
                                return Err(de::Error::duplicate_field("starting_state"));
                            }
                            starting_state = Some(map.next_value()?);
                        }
                        Field::States => {
                            if states.is_some() {
                                return Err(de::Error::duplicate_field("states"));
                            }
                            states = Some(map.next_value()?);
                        }
                        Field::Edges => {
                            if edges.is_some() {
                                return Err(de::Error::duplicate_field("edges"));
                            }
                            edges = Some(map.next_value()?);
                        }
                    }
                }

                let mut states = states.ok_or_else(|| de::Error::missing_field("states"))?;
                let edges = edges.unwrap_or_default();

                // Sort states by ID to ensure correct node indices
                states.sort_by_key(|s| s.id);

                // Build the graph
                let mut inner = DiGraph::new();
                
                // Add all states as nodes in ID order
                for state_repr in states {
                    inner.add_node(state_repr.state);
                }
                
                // Add all edges
                for edge_repr in edges {
                    let from = NodeIndex::new(edge_repr.from);
                    let to = NodeIndex::new(edge_repr.to);
                    inner.add_edge(from, to, edge_repr.edge);
                }

                Ok(HadlGraph { inner })
            }
        }

        deserializer.deserialize_struct("HadlGraph", &["starting_state", "states", "edges"], HadlGraphVisitor)
    }
}

/// Internal representation for state serialization with ID.
#[derive(Serialize, Deserialize)]
struct StateRepr {
    id: usize,
    #[serde(flatten)]
    state: State,
}

/// Internal representation for edge serialization.
#[derive(Serialize, Deserialize)]
struct EdgeRepr {
    from: usize,
    to: usize,
    #[serde(flatten)]
    edge: Edge,
}

/// Returns the meta-schema describing valid HadlGraph JSON objects.
pub fn graph_meta_schema() -> SchemaType {
    let mut properties = HashMap::new();
    
    // starting_state: optional integer (nullable)
    properties.insert("starting_state".to_string(), SchemaType::Integer { 
        minimum: Some(0), 
        maximum: None 
    });
    
    // arg schema for inputs
    let mut arg_props = HashMap::new();
    arg_props.insert("name".to_string(), SchemaType::string());
    arg_props.insert("schema".to_string(), types::schema::meta_schema());
    let arg_schema = SchemaType::Object {
        properties: arg_props,
        required: vec!["name".to_string(), "schema".to_string()],
    };
    
    // states: array of state objects with id
    let mut state_props = HashMap::new();
    state_props.insert("id".to_string(), SchemaType::Integer { minimum: Some(0), maximum: None });
    state_props.insert("type".to_string(), SchemaType::Enum(vec![
        "user".to_string(),
        "tool".to_string(),
        "plugin".to_string(),
    ]));
    state_props.insert("prompt".to_string(), SchemaType::string());
    state_props.insert("description".to_string(), SchemaType::string());
    state_props.insert("policies".to_string(), SchemaType::Array {
        items: Box::new(SchemaType::string()),
        min_items: None,
        max_items: None,
    });
    state_props.insert("plugin_type".to_string(), SchemaType::string());
    state_props.insert("command".to_string(), SchemaType::string());
    state_props.insert("inputs".to_string(), SchemaType::Array {
        items: Box::new(arg_schema),
        min_items: None,
        max_items: None,
    });
    state_props.insert("output".to_string(), types::schema::meta_schema());
    
    properties.insert("states".to_string(), SchemaType::Array {
        items: Box::new(SchemaType::Object { 
            properties: state_props,
            required: vec!["id".to_string(), "type".to_string(), "output".to_string()],
        }),
        min_items: Some(1),
        max_items: None,
    });
    
    // edges: array of edge objects with binding
    let mut edge_props = HashMap::new();
    edge_props.insert("from".to_string(), SchemaType::Integer { minimum: Some(0), maximum: None });
    edge_props.insert("to".to_string(), SchemaType::Integer { minimum: Some(0), maximum: None });
    edge_props.insert("edge".to_string(), SchemaType::Enum(vec![
        "ok".to_string(),
        "err".to_string(),
    ]));
    edge_props.insert("binding".to_string(), SchemaType::string());
    
    properties.insert("edges".to_string(), SchemaType::Array {
        items: Box::new(SchemaType::Object { 
            properties: edge_props,
            required: vec!["from".to_string(), "to".to_string(), "edge".to_string(), "binding".to_string()],
        }),
        min_items: None,
        max_items: None,
    });
    
    SchemaType::Object { 
        properties,
        required: vec!["states".to_string()],
    }
}

impl HasSchema for HadlGraph {
    fn validate(&self, schema: &SchemaType) -> Result<(), ValidationError> {
        // Serialize self to JSON and validate
        let json = serde_json::to_value(self)
            .map_err(|e| ValidationError::TypeMismatch { 
                expected: "valid JSON".to_string(), 
                found: e.to_string() 
            })?;
        let value = types::Value::from(json);
        value.validate(schema)
    }
    
    fn infer(&self) -> Result<SchemaType, InferenceError> {
        // HadlGraph's schema is always the graph meta-schema
        Ok(graph_meta_schema())
    }
}

impl HadlGraph {
    /// Creates a new empty HADL graph.
    pub fn new() -> Self {
        Self {
            inner: DiGraph::new(),
        }
    }

    /// Adds a User state node that prompts for input.
    /// Entry nodes should pass empty `inputs`.
    pub fn add_user(
        &mut self,
        prompt: impl Into<String>,
        inputs: Vec<Arg>,
        output: SchemaType,
    ) -> NodeIndex {
        self.inner.add_node(State::User {
            prompt: prompt.into(),
            inputs,
            output,
        })
    }

    /// Adds a Tool state node that invokes a tool with the given description.
    pub fn add_tool(
        &mut self,
        description: impl Into<String>,
        inputs: Vec<Arg>,
        output: SchemaType,
    ) -> NodeIndex {
        self.inner.add_node(State::Tool {
            description: description.into(),
            policies: vec![],
            inputs,
            output,
        })
    }

    /// Adds a Plugin state node that executes a plugin with the given type and command.
    pub fn add_plugin(
        &mut self,
        plugin_type: impl Into<String>,
        command: impl Into<String>,
        inputs: Vec<Arg>,
        output: SchemaType,
    ) -> NodeIndex {
        self.inner.add_node(State::Plugin {
            plugin_type: plugin_type.into(),
            command: command.into(),
            inputs,
            output,
        })
    }

    /// Connects two nodes with the specified edge type and binding.
    pub fn connect(&mut self, from: NodeIndex, to: NodeIndex, edge: Edge) {
        self.inner.add_edge(from, to, edge);
    }

    /// Returns the underlying petgraph for traversal.
    pub fn inner(&self) -> &DiGraph<State, Edge> {
        &self.inner
    }

    /// Returns an iterator over all node indices.
    pub fn node_indices(&self) -> impl Iterator<Item = NodeIndex> + '_ {
        self.inner.node_indices()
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

    /// Finds the next node following the specified edge kind from the given node.
    pub fn follow_edge(&self, from: NodeIndex, edge_kind: EdgeKind) -> Option<NodeIndex> {
        self.inner
            .edges(from)
            .find(|e| e.weight().kind == edge_kind)
            .map(|e| e.target())
    }

    /// Returns all outgoing edges from a node.
    pub fn outgoing_edges(&self, from: NodeIndex) -> Vec<(NodeIndex, &Edge)> {
        self.inner
            .edges(from)
            .map(|e| (e.target(), e.weight()))
            .collect()
    }

    /// Returns all incoming edges to a node with their source.
    pub fn incoming_edges(&self, to: NodeIndex) -> Vec<(NodeIndex, &Edge)> {
        use petgraph::Direction;
        self.inner
            .edges_directed(to, Direction::Incoming)
            .map(|e| (e.source(), e.weight()))
            .collect()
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

    #[test]
    fn test_example_graph() {
        let mut graph = HadlGraph::new();

        // Entry node (no inputs)
        let s1 = graph.add_user(
            "What data schema are we building today?",
            vec![],
            SchemaType::string(),
        );
        // Tool takes the user input
        let s2 = graph.add_tool(
            "Create a schema for the user's prompt",
            vec![Arg::new("request", SchemaType::string())],
            SchemaType::object(std::collections::HashMap::new()),
        );
        // Confirmation takes the schema
        let s3 = graph.add_user(
            "Does this look ok?",
            vec![Arg::new("schema", SchemaType::object(std::collections::HashMap::new()))],
            SchemaType::Boolean,
        );

        graph.connect(s1, s2, Edge::ok("request"));
        graph.connect(s2, s3, Edge::ok("schema"));
        graph.connect(s3, s2, Edge::err("request"));

        assert_eq!(graph.node_count(), 3);
        assert_eq!(graph.edge_count(), 3);
        assert_eq!(graph.start_node(), Some(s1));
        assert_eq!(graph.follow_edge(s1, EdgeKind::Ok), Some(s2));
        assert_eq!(graph.follow_edge(s2, EdgeKind::Ok), Some(s3));
        assert_eq!(graph.follow_edge(s3, EdgeKind::Err), Some(s2));
    }

    #[test]
    fn test_plugin_node() {
        let mut graph = HadlGraph::new();

        let s1 = graph.add_user("Enter JS code:", vec![], SchemaType::string());
        let s2 = graph.add_plugin(
            "javascript",
            "return input.toUpperCase();",
            vec![Arg::new("input", SchemaType::string())],
            SchemaType::string(),
        );

        graph.connect(s1, s2, Edge::ok("input"));

        assert_eq!(graph.node_count(), 2);
        assert_eq!(graph.start_node(), Some(s1));
        
        // Verify the plugin state is stored correctly
        let state = graph.get_state(s2).unwrap();
        match state {
            State::Plugin { plugin_type, command, inputs, .. } => {
                assert_eq!(plugin_type, "javascript");
                assert_eq!(command, "return input.toUpperCase();");
                assert_eq!(inputs.len(), 1);
                assert_eq!(inputs[0].name, "input");
            }
            _ => panic!("Expected Plugin state"),
        }
    }

    #[test]
    fn test_plugin_serialization() {
        let mut graph = HadlGraph::new();
        graph.add_plugin("bash", "echo hello", vec![], SchemaType::string());

        // Serialize to JSON
        let json = serde_json::to_string(&graph).unwrap();
        assert!(json.contains("\"type\":\"plugin\""));
        assert!(json.contains("\"plugin_type\":\"bash\""));
        assert!(json.contains("\"command\":\"echo hello\""));
        assert!(json.contains("\"output\""));

        // Deserialize back
        let parsed: HadlGraph = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.node_count(), 1);
        
        let state = parsed.get_state(petgraph::graph::NodeIndex::new(0)).unwrap();
        match state {
            State::Plugin { plugin_type, command, .. } => {
                assert_eq!(plugin_type, "bash");
                assert_eq!(command, "echo hello");
            }
            _ => panic!("Expected Plugin state"),
        }
    }

    #[test]
    fn test_edge_serialization() {
        let mut graph = HadlGraph::new();
        let s1 = graph.add_user("Enter name:", vec![], SchemaType::string());
        let s2 = graph.add_plugin(
            "javascript",
            "name.toUpperCase()",
            vec![Arg::new("name", SchemaType::string())],
            SchemaType::string(),
        );
        graph.connect(s1, s2, Edge::ok("name"));

        // Serialize to JSON
        let json = serde_json::to_string(&graph).unwrap();
        assert!(json.contains("\"edge\":\"ok\""));
        assert!(json.contains("\"binding\":\"name\""));

        // Deserialize back
        let parsed: HadlGraph = serde_json::from_str(&json).unwrap();
        let edges = parsed.outgoing_edges(petgraph::graph::NodeIndex::new(0));
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].1.kind, EdgeKind::Ok);
        assert_eq!(edges[0].1.binding, "name");
    }

    #[test]
    fn test_fan_in() {
        let mut graph = HadlGraph::new();
        
        // Two entry nodes feeding into one
        let s1 = graph.add_user("Enter A:", vec![], SchemaType::Integer { minimum: None, maximum: None });
        let s2 = graph.add_user("Enter B:", vec![], SchemaType::Integer { minimum: None, maximum: None });
        let s3 = graph.add_plugin(
            "javascript",
            "a + b",
            vec![
                Arg::new("a", SchemaType::Integer { minimum: None, maximum: None }),
                Arg::new("b", SchemaType::Integer { minimum: None, maximum: None }),
            ],
            SchemaType::Integer { minimum: None, maximum: None },
        );

        graph.connect(s1, s3, Edge::ok("a"));
        graph.connect(s2, s3, Edge::ok("b"));

        assert_eq!(graph.node_count(), 3);
        assert_eq!(graph.edge_count(), 2);
        
        // s3 should have 2 incoming edges
        let incoming = graph.incoming_edges(s3);
        assert_eq!(incoming.len(), 2);
    }
}
