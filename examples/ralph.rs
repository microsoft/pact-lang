use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        type Requirement = { title: String, description: String }
        type ImplResult = { completed: String, subtasks: [Requirement] }

        workflow ralph() -> String {
            let goal = user "What would you like to build?"
            var requirements: [Requirement] = tool "Break this goal into a prioritized list of requirements. Each requirement has a title and description:\n{goal}" as "planner"
            var done: Bool = false
            while (done != true) {
                let current: Requirement = tool "Pop the first requirement from this list and return it:\n{requirements}" as "planner"
                let remaining: [Requirement] = tool "Return this list with the first item removed:\n{requirements}" as "planner"
                requirements = remaining
                user "Working on: {current.title}\n{current.description}"
                let result: ImplResult = tool "Implement this requirement. Return what was completed, and any new subtasks that were discovered:\n{current.title}: {current.description}" as "implementer"
                user "Completed: {result.completed}"
                if (result.subtasks != []) {
                    requirements = tool "Prepend these new subtasks to the front of the requirements list:\nNew: {result.subtasks}\nExisting: {requirements}" as "planner"
                }
                done = tool "Is this list empty? Answer true or false:\n{requirements}"
            }
            tool "Summarize everything that was accomplished" as "summarizer"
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
