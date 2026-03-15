use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        workflow architect() -> String {
            let request = user "What kind of workflow do you want to create?"
            var approved: Bool = false
            var wf: String = tool "Generate a HADL workflow for: {request}"
            while (approved != true) {
                let feedback = user "Does this look ok? (yes to save, or provide feedback)\n{wf}"
                approved = tool "Did the user approve? {feedback}"
                if (approved != true) {
                    wf = tool "Revise the workflow based on feedback: {feedback}"
                }
            }
            let save_path = user "Where to save? (e.g., ./my-workflow.json)"
            tool "Save workflow to: {save_path}"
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
