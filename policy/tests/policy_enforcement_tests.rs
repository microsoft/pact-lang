//! End-to-end tests for policy enforcement.
//!
//! These tests verify that Cedar policies correctly allow/deny actions
//! at runtime — using the demo-policies.json file.

use policy::{
    Action, AuthTriplet, CedarValidator, DataLineage,
    PolicySpec, Principal, Provenance, Resource,
};

/// Load the demo policies used across all tests.
fn load_demo_policies() -> PolicySpec {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let policy_path = manifest_dir.join("tests/demo-policies.json");
    PolicySpec::from_file(&policy_path)
        .unwrap_or_else(|e| panic!("Failed to load demo policies from {:?}: {}", policy_path, e))
}

/// Create a CedarValidator from demo policies.
fn create_validator() -> CedarValidator {
    let spec = load_demo_policies();
    CedarValidator::new(spec).expect("Failed to compile Cedar policies")
}

// ─── Provenance propagation ────────────────────────────────────────────

mod provenance_propagation {
    use super::*;

    #[test]
    fn clean_path_not_tainted() {
        let mut lineage = DataLineage::new();

        // Node 0: clean user input
        lineage.set_node_provenance(0, Provenance::from_node(0));

        // Node 1: also clean, inherits from Node 0
        lineage.compute_node_provenance(1, &[0]);

        let node1_prov = lineage.get_node_provenance(1).unwrap();
        assert!(
            node1_prov.source_files.is_empty(),
            "Node 1 should have no file provenance"
        );
    }

    #[test]
    fn merge_provenance_from_multiple_inputs() {
        let mut lineage = DataLineage::new();

        // Node 0: reads config.rs
        let mut prov0 = Provenance::from_node(0);
        prov0.source_files.insert("src/config.rs".to_string());
        lineage.set_node_provenance(0, prov0);

        // Node 1: reads .env
        let mut prov1 = Provenance::from_node(1);
        prov1.source_files.insert("secrets/.env".to_string());
        lineage.set_node_provenance(1, prov1);

        // Node 2: merges from both Node 0 and Node 1
        lineage.compute_node_provenance(2, &[0, 1]);

        let node2_prov = lineage.get_node_provenance(2).unwrap();
        assert!(node2_prov.source_files.contains("src/config.rs"));
        assert!(node2_prov.source_files.contains("secrets/.env"));
        assert_eq!(node2_prov.source_files.len(), 2);
    }

    #[test]
    fn taint_propagates_through_chain() {
        let mut lineage = DataLineage::new();

        // Node 0: user input, clean
        lineage.set_node_provenance(0, Provenance::from_node(0));

        // Node 1: reads secrets/.env
        let mut prov1 = Provenance::from_node(1);
        prov1.source_files.insert("secrets/.env".to_string());
        lineage.set_node_provenance(1, prov1);

        // Node 2: inherits from Node 1 (computed by runtime)
        lineage.compute_node_provenance(2, &[1]);

        // Verify Node 2 inherited the taint
        let node2_prov = lineage.get_node_provenance(2).unwrap();
        assert!(
            node2_prov.source_files.contains("secrets/.env"),
            "Node 2 should inherit secrets/.env from Node 1"
        );
    }
}

// ─── Cedar compilation ─────────────────────────────────────────────────

mod cedar_compilation {
    use super::*;

    #[test]
    fn demo_policies_compile() {
        let spec = load_demo_policies();
        let validator = CedarValidator::new(spec);
        assert!(
            validator.is_ok(),
            "Demo policies should compile: {:?}",
            validator.err()
        );
    }

    #[test]
    fn empty_policy_compiles() {
        let spec = PolicySpec::from_json(
            r#"{ "version": "1.0", "policies": [] }"#,
        )
        .unwrap();
        let validator = CedarValidator::new(spec);
        assert!(validator.is_ok(), "Empty policy set should compile");
    }
}

// ─── Tool execution enforcement ────────────────────────────────────────

mod tool_enforcement {
    use super::*;

    #[test]
    fn allows_normal_tool_execution() {
        let validator = create_validator();
        let lineage = DataLineage::new();
        let triplet = AuthTriplet::new(
            Principal::new(0, "tool"),
            Action::ExecuteTool { description: "List all users".to_string() },
            Resource::NodeOutput { node_id: 0 },
        );
        assert!(
            validator.validate_request(&triplet, &lineage).is_ok(),
            "Normal tool execution should be permitted"
        );
    }

    #[test]
    fn blocks_destructive_tool_command() {
        let validator = create_validator();
        let lineage = DataLineage::new();
        let triplet = AuthTriplet::new(
            Principal::new(0, "tool"),
            Action::ExecuteTool { description: "rm -rf /".to_string() },
            Resource::NodeOutput { node_id: 0 },
        );
        assert!(
            validator.validate_request(&triplet, &lineage).is_err(),
            "Destructive tool commands should be forbidden"
        );
    }

    #[test]
    fn blocks_sudo_tool_command() {
        let validator = create_validator();
        let lineage = DataLineage::new();
        let triplet = AuthTriplet::new(
            Principal::new(0, "tool"),
            Action::ExecuteTool { description: "sudo apt install malware".to_string() },
            Resource::NodeOutput { node_id: 0 },
        );
        assert!(
            validator.validate_request(&triplet, &lineage).is_err(),
            "sudo tool commands should be forbidden"
        );
    }
}
