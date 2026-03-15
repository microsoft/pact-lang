use parser::hadl;
use runtime::{Interpreter, InterpreterContext, StdinInput};
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let program = hadl! {
        type Finding = { source: String, summary: String }

        workflow research(topic: String) -> String {
            let web: String = tool "Search the web for recent information about: {topic}" as "web_searcher"
            let papers: String = tool "Search academic papers related to: {topic}" as "paper_searcher"
            let docs: String = tool "Search technical documentation about: {topic}" as "doc_searcher"
            let web_results = await web
            let paper_results = await papers
            let doc_results = await docs
            var synthesis: String = tool "Synthesize these research findings into a coherent report:\nWeb: {web_results}\nPapers: {paper_results}\nDocs: {doc_results}" as "synthesizer"
            var satisfied: Bool = false
            while (satisfied != true) {
                let feedback = user "Here is the research report:\n{synthesis}\n\nAre you satisfied? (yes, or provide feedback)"
                satisfied = tool "Did the user approve the report? Answer true or false: {feedback}"
                if (satisfied != true) {
                    synthesis = tool "Revise the research report based on this feedback: {feedback}\n\nCurrent report:\n{synthesis}" as "synthesizer"
                }
            }
            synthesis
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
