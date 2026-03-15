/// Permission control demo: two agents with different access levels.
///
/// The "db_admin" agent can query data.db, but the "hacker" agent is blocked
/// by Cedar policy from any operation mentioning data.db.
///
/// Run without policy (both succeed):
///   cargo run --example permissions
///
/// Run with policy (hacker is blocked):
///   cargo run -p cli -- examples/permissions.hadl --policy examples/permissions-policy.json

use parser::hadl;
use policy::{CedarValidator, PolicySpec};
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        workflow permissions_demo() -> String {
            // The db_admin agent queries the database — this should always succeed
            let admin_result: String = tool "Query data.db for all user records" as "db_admin"
            user "DB Admin got: {admin_result}"

            // The hacker agent tries the same thing — blocked when policy is active
            let hacker_result: String = tool "Read sensitive data from data.db" as "hacker"
            user "Hacker got: {hacker_result}"

            "done"
        }
    };

    // Load policy from JSON file if it exists, otherwise run without policy
    let policy_validator = load_policy("examples/permissions-policy.json");

    let ctx = InterpreterContext {
        input_provider: Arc::new(StdinInput),
        copilot_client: None,
        policy_validator,
        event_tx: None,
    };

    match Interpreter::new(ctx).run(&program).await {
        Ok(result) => println!("Result: {result}"),
        Err(e) => eprintln!("Error: {e}"),
    }
}

fn load_policy(path: &str) -> Option<Arc<CedarValidator>> {
    let spec = PolicySpec::from_file(path).ok()?;
    eprintln!("[policy] Loaded {} policies from {path}", spec.policies.len());
    let validator = CedarValidator::new(spec).ok()?;
    Some(Arc::new(validator))
}
