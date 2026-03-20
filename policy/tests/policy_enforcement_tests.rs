//! End-to-end tests for policy enforcement.
//!
//! These tests verify that Cedar policies correctly allow/deny actions
//! at runtime — using the demo-policies.json file.

use policy::{
    Action, AuthTriplet, CedarValidator,
    PolicySpec, Principal, Resource,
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
        let triplet = AuthTriplet::new(
            Principal::new(0, "tool"),
            Action::ExecuteTool { description: "List all users".to_string() },
            Resource::NodeOutput { node_id: 0 },
        );
        assert!(
            validator.validate_request(&triplet).is_ok(),
            "Normal tool execution should be permitted"
        );
    }

    #[test]
    fn blocks_destructive_tool_command() {
        let validator = create_validator();
        let triplet = AuthTriplet::new(
            Principal::new(0, "tool"),
            Action::ExecuteTool { description: "rm -rf /".to_string() },
            Resource::NodeOutput { node_id: 0 },
        );
        assert!(
            validator.validate_request(&triplet).is_err(),
            "Destructive tool commands should be forbidden"
        );
    }

    #[test]
    fn blocks_sudo_tool_command() {
        let validator = create_validator();
        let triplet = AuthTriplet::new(
            Principal::new(0, "tool"),
            Action::ExecuteTool { description: "sudo apt install malware".to_string() },
            Resource::NodeOutput { node_id: 0 },
        );
        assert!(
            validator.validate_request(&triplet).is_err(),
            "sudo tool commands should be forbidden"
        );
    }
}
