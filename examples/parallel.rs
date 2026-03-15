use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        workflow parallel_demo() -> Size {
            let x = user "Enter a number:"
            let doubled: String = tool "Compute {x} * 2"
            let shifted: String = tool "Compute {x} + 10"
            let d = await doubled
            let s = await shifted
            let result: Size = tool "Compute {d} + {s}"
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
