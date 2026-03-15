use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        workflow schema_builder() -> Schema {
            var request = user "What data schema are we building today?"
            var retry: Bool = true
            var schema: Schema = tool "Create a JSON schema for: {request}"
            while (retry) {
                request = user "Does this schema look ok? Provide feedback:\n{schema}"
                retry = tool "convert {request} to Bool"
                if (retry) {
                    user "Apologies, retrying..."
                    schema = tool "Create a JSON schema for: {request}"
                }
            }
            schema
        }
    };
    let ctx = InterpreterContext {
        input_provider: Arc::new(StdinInput),
        copilot_client: None,
        policy_validator: None,
        event_tx: None,
    };
    let result = Interpreter::new(ctx).run(&program).await.unwrap();
    println!("{result}");
}
