use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        workflow plugin_demo() -> String {
            var cont: Bool = true
            var last_result = ""
            while (cont) {
                let text = user "Enter some text to transform:"
                last_result = tool "Transform: uppercase and count length of {text}"
                user "Result: {last_result}"
                cont = tool "Ask if they want to continue"
            }
            last_result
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
