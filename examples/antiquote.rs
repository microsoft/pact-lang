use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let custom_prompt = "What is your name?";
    let tool_desc = "Generate a friendly greeting";

    let program = hadl! {
        workflow antiquote_demo() -> String {
            let name = user #custom_prompt
            let greeting: String = tool #tool_desc
            let farewell: String = tool #(format!("Say goodbye to {}", "world"))
            user "Here is your greeting: {greeting}"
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
