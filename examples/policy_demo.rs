use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        type Analysis = { filename: String, line_count: Size, summary: String }

        workflow policy_demo() -> Analysis {
            let file_path = user "Enter the path of a file to analyze:"
            let result: Analysis = tool "Analyze file at {file_path}: report filename, line count, and summary"
            result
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
