use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        type ReviewComment = { file: String, line: Size, severity: String, message: String }
        type ReviewSummary = { comments: [ReviewComment], verdict: String }

        workflow code_review(diff: String) -> ReviewSummary {
            let files: [String] = tool "List the files changed in this diff:\n{diff}"
            var comments: [ReviewComment] = []
            for file in files {
                let file_diff: String = tool "Extract the diff for {file} from:\n{diff}"
                let review: [ReviewComment] = tool "Review this diff for bugs, security issues, and style problems. Return structured comments with file, line, severity, and message:\n{file_diff}"
                for comment in review {
                    comments = tool "Append {comment} to {comments}"
                }
            }
            let verdict: String = tool "Based on these review comments, give an overall verdict (approve, request-changes, or comment):\n{comments}"
            { comments = comments, verdict = verdict }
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
