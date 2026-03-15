use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        type Task = { id: Size, title: String, description: String, status: String }
        type Plan = { goal: String, tasks: [Task] }

        workflow planner() -> Plan {
            let goal = user "What is your goal?"
            let tasks: [Task] = tool "Break this goal into 3-5 actionable subtasks. Return a list with id, title, description, and status='pending' for each:\n{goal}"
            var plan = { goal = goal, tasks = tasks }
            for task in plan.tasks {
                let detail: String = tool "Elaborate on this task with concrete steps:\n{task.title}: {task.description}"
                let approval = user "Task: {task.title}\n\nDetails: {detail}\n\nApprove this task? (yes/no)"
                if (tool "Did the user approve? Answer true or false: {approval}") {
                    plan = { plan | tasks = tool "Update task {task.id} status to 'approved' in: {plan.tasks}" }
                } else {
                    plan = { plan | tasks = tool "Update task {task.id} status to 'rejected' in: {plan.tasks}" }
                }
            }
            plan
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
