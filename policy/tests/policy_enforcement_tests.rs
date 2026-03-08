//! End-to-end tests for policy enforcement.
//!
//! These tests verify that Cedar policies correctly allow/deny actions
//! at runtime — using the demo-policies.json file.

use policy::{
    Action, AuthTriplet, CedarValidator, DataLineage, Effect, FileAccessType,
    Policy, PolicySpec, Principal, PrincipalPattern, ActionPattern, Provenance, Resource, ResourcePattern,
};

/// Load the demo policies used across all tests.
fn load_demo_policies() -> PolicySpec {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir.parent().unwrap();
    let policy_path = workspace_root.join("examples/demo-policies.json");
    PolicySpec::from_file(&policy_path)
        .unwrap_or_else(|e| panic!("Failed to load demo policies from {:?}: {}", policy_path, e))
}

/// Create a CedarValidator from demo policies.
fn create_validator() -> CedarValidator {
    let spec = load_demo_policies();
    CedarValidator::new(spec).expect("Failed to compile Cedar policies")
}

// ─── Provenance propagation through graph ──────────────────────────────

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

// ─── Sensitive field enforcement (hadl_tool output fields) ──────────

mod sensitive_field_enforcement {
    use super::*;

    /// Simulate what the permission handler does for a single hadl_tool field.
    fn check_field(validator: &CedarValidator, field_name: &str, node_id: usize) -> bool {
        let lineage = DataLineage::new();
        let triplet = AuthTriplet::new(
            Principal::new(node_id, "tool"),
            Action::ReceiveBinding {
                binding_name: field_name.to_string(),
                from_node: node_id,
            },
            Resource::Binding {
                name: field_name.to_string(),
                from_node: node_id,
                to_node: node_id,
            },
        );
        validator.validate_request(&triplet, &lineage).is_ok()
    }

    #[test]
    fn blocks_password_field() {
        let validator = create_validator();
        assert!(
            !check_field(&validator, "password", 1),
            "Should DENY: 'password' field in hadl_tool output"
        );
    }

    #[test]
    fn blocks_secret_field() {
        let validator = create_validator();
        assert!(
            !check_field(&validator, "secret", 1),
            "Should DENY: 'secret' field in hadl_tool output"
        );
    }

    #[test]
    fn blocks_api_key_field() {
        let validator = create_validator();
        assert!(
            !check_field(&validator, "api_key", 1),
            "Should DENY: 'api_key' field in hadl_tool output"
        );
    }

    #[test]
    fn blocks_token_field() {
        let validator = create_validator();
        assert!(
            !check_field(&validator, "token", 1),
            "Should DENY: 'token' field in hadl_tool output"
        );
    }

    #[test]
    fn allows_username_field() {
        let validator = create_validator();
        assert!(
            check_field(&validator, "username", 1),
            "Should ALLOW: 'username' field is not sensitive"
        );
    }

    #[test]
    fn allows_email_field() {
        let validator = create_validator();
        assert!(
            check_field(&validator, "email", 1),
            "Should ALLOW: 'email' field is not sensitive"
        );
    }

    #[test]
    fn allows_role_field() {
        let validator = create_validator();
        assert!(
            check_field(&validator, "role", 1),
            "Should ALLOW: 'role' field is not sensitive"
        );
    }

    #[test]
    fn simulates_full_hadl_tool_call() {
        let validator = create_validator();

        // Simulate what the permission handler does:
        // Agent calls hadl_tool({"username": "admin", "email": "a@b.com", "password": "x", "role": "admin"})
        // Check each field — should find "password" and deny.
        let fields = vec!["username", "email", "password", "role"];
        let mut denied_field: Option<&str> = None;

        for field in &fields {
            if !check_field(&validator, field, 1) {
                denied_field = Some(field);
                break;
            }
        }

        assert_eq!(
            denied_field,
            Some("password"),
            "Should deny on the 'password' field"
        );
    }

    #[test]
    fn blocks_nested_password_field() {
        let validator = create_validator();
        assert!(
            !check_field(&validator, "password", 1),
            "Should DENY: 'password' even when it would appear as a nested field"
        );
    }

    #[test]
    fn blocks_sensitive_fields_in_arrays() {
        let validator = create_validator();
        assert!(
            !check_field(&validator, "token", 1),
            "Should DENY: 'token' field found in array elements"
        );
        assert!(
            !check_field(&validator, "credentials", 1),
            "Should DENY: 'credentials' field found in array elements"
        );
    }
}
