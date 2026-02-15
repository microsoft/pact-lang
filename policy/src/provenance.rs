//! Data provenance tracking for workflows.
//!
//! Provenance is kept separate from triplets and queried by policy evaluators.
//! This allows policies to make decisions based on data lineage without
//! embedding provenance in every authorization fact.

use std::collections::{HashMap, HashSet};

/// Tracks the provenance (origin) of data in the workflow.
/// 
/// Policy evaluators query this to check conditions like:
/// - "Does this binding come from a .env file?"
/// - "Has this data flowed through a sensitive node?"
#[derive(Debug, Clone, Default)]
pub struct DataLineage {
    /// Maps node ID to all file paths that contributed to its output
    node_provenance: HashMap<usize, Provenance>,
}

/// The provenance (data lineage) for a piece of data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    /// Source files that contributed to this data
    pub source_files: HashSet<String>,
    /// Source nodes that contributed to this data
    pub source_nodes: HashSet<usize>,
    /// Whether this data is tainted (from a sensitive source)
    pub is_tainted: bool,
}

impl Provenance {
    pub fn new() -> Self {
        Self {
            source_files: HashSet::new(),
            source_nodes: HashSet::new(),
            is_tainted: false,
        }
    }

    pub fn from_file(path: impl Into<String>) -> Self {
        let mut prov = Self::new();
        prov.source_files.insert(path.into());
        prov
    }

    pub fn from_node(node_id: usize) -> Self {
        let mut prov = Self::new();
        prov.source_nodes.insert(node_id);
        prov
    }

    /// Merge another provenance into this one (union operation)
    pub fn merge(&mut self, other: &Provenance) {
        self.source_files.extend(other.source_files.iter().cloned());
        self.source_nodes.extend(other.source_nodes.iter().copied());
        self.is_tainted |= other.is_tainted;
    }

    /// Mark this provenance as tainted
    pub fn mark_tainted(&mut self) {
        self.is_tainted = true;
    }
}

impl Default for Provenance {
    fn default() -> Self {
        Self::new()
    }
}

impl DataLineage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the provenance for a node's output
    pub fn set_node_provenance(&mut self, node_id: usize, provenance: Provenance) {
        self.node_provenance.insert(node_id, provenance);
    }

    /// Get the provenance for a node's output
    pub fn get_node_provenance(&self, node_id: usize) -> Option<&Provenance> {
        self.node_provenance.get(&node_id)
    }

    /// Compute provenance for a node by merging all its inputs
    pub fn compute_node_provenance(&mut self, node_id: usize, input_nodes: &[usize]) -> Provenance {
        let mut provenance = Provenance::new();
        provenance.source_nodes.insert(node_id);

        for &input_node in input_nodes {
            if let Some(input_prov) = self.node_provenance.get(&input_node) {
                provenance.merge(input_prov);
            }
        }

        self.node_provenance.insert(node_id, provenance.clone());
        provenance
    }
}
