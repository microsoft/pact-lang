use syntax::*;

fn p(input: &str) -> syn::Result<Program> { syn::parse_str(input) }

#[test]
fn parse_hello() {
    p(r#"
        workflow hello() -> String {
            let name = user "What is your name?";
            let greeting = tool "Generate a warm, personalized greeting for {name}";
            user "Here you go: {greeting}"
        }
    "#).unwrap();
}

#[test]
fn parse_code_review() {
    p(r#"
        type ReviewComment = { file: String, line: Size, severity: String, message: String }
        type ReviewSummary = { comments: [ReviewComment], verdict: String }

        workflow code_review(diff: String) -> ReviewSummary {
            let files = tool "List the files changed in this diff:\n{diff}";
            var comments: [ReviewComment] = [];
            for file in files {
                let file_diff = tool "Extract the diff for {file} from:\n{diff}";
                let review = tool "Review this diff for bugs, security issues, and style problems. Return structured comments with file, line, severity, and message:\n{file_diff}";
                for comment in review {
                    comments = tool "Append {comment} to {comments}"
                }
            };
            let verdict = tool "Based on these review comments, give an overall verdict (approve, request-changes, or comment):\n{comments}";
            { comments = comments, verdict = verdict }
        }
    "#).unwrap();
}

#[test]
fn parse_research() {
    p(r#"
        type Finding = { source: String, summary: String }

        workflow research(topic: String) -> String {
            let web = tool "Search the web for recent information about: {topic}";
            let papers = tool "Search academic papers related to: {topic}";
            let docs = tool "Search technical documentation about: {topic}";
            let web_results = await web;
            let paper_results = await papers;
            let doc_results = await docs;
            var synthesis = tool "Synthesize these research findings into a coherent report:\nWeb: {web_results}\nPapers: {paper_results}\nDocs: {doc_results}";
            var satisfied: Bool = false;
            while (satisfied != true) {
                let feedback = user "Here is the research report:\n{synthesis}\n\nAre you satisfied? (yes, or provide feedback)";
                satisfied = tool "Did the user approve the report? Answer true or false: {feedback}";
                if (satisfied != true) {
                    synthesis = tool "Revise the research report based on this feedback: {feedback}\n\nCurrent report:\n{synthesis}"
                }
            };
            synthesis
        }
    "#).unwrap();
}

#[test]
fn parse_planner() {
    p(r#"
        type Task = { id: Size, title: String, description: String, status: String }
        type Plan = { goal: String, tasks: [Task] }

        workflow planner() -> Plan {
            let goal = user "What is your goal?";
            let tasks = tool "Break this goal into 3-5 actionable subtasks. Return a list with id, title, description, and status='pending' for each:\n{goal}";
            var plan = { goal = goal, tasks = tasks };
            for task in plan.tasks {
                let detail = tool "Elaborate on this task with concrete steps:\n{task.title}: {task.description}";
                let approval = user "Task: {task.title}\n\nDetails: {detail}\n\nApprove this task? (yes/no)";
                let approved = tool "Did the user approve? Answer true or false: {approval}";
                if (approved == true) {
                    plan = { plan | tasks = tool "Update task {task.id} status to 'approved' in: {plan.tasks}" }
                } else {
                    plan = { plan | tasks = tool "Update task {task.id} status to 'rejected' in: {plan.tasks}" }
                }
            };
            plan
        }
    "#).unwrap();
}

#[test]
fn parse_ralph() {
    p(r#"
        type Requirement = { title: String, description: String }
        type ImplResult = { completed: String, subtasks: [Requirement] }

        workflow ralph() -> String {
            let goal = user "What would you like to build?";
            var requirements = tool "Break this goal into a prioritized list of requirements. Each requirement has a title and description:\n{goal}";
            var done: Bool = false;
            while (done != true) {
                let current = tool "Pop the first requirement from this list and return it:\n{requirements}";
                let remaining = tool "Return this list with the first item removed:\n{requirements}";
                requirements = remaining;
                user "Working on: {current.title}\n{current.description}";
                let result: ImplResult = tool "Implement this requirement. Return what was completed, and any new subtasks that were discovered:\n{current.title}: {current.description}";
                user "Completed: {result.completed}";
                if (result.subtasks != []) {
                    requirements = tool "Prepend these new subtasks to the front of the requirements list:\nNew: {result.subtasks}\nExisting: {requirements}"
                };
                done = tool "Is this list empty? Answer true or false:\n{requirements}"
            };
            tool "Summarize everything that was accomplished"
        }
    "#).unwrap();
}

fn main() {}
