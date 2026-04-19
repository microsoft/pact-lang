type Subtask = Schema
type PlanResult = Schema

workflow planner() -> String {
    let goal = ask "What is the goal?"
    let plan: PlanResult = gen "Create a plan with subtasks for: `goal`" as "planner"
    say "Plan: `plan.summary`"

    var remaining: Schema = js plan.subtasks
    while (remaining != js { [] }) {
        let current: Subtask = gen "Pick the next undone subtask from: `remaining`"
        let result: String = gen "Implement: `current.title`" as "implementer"
        say "Completed `current.title`: `result`"
        remaining = gen "Remove completed subtask from: `remaining`"
    }
    gen "Summarize all completed work" as "summarizer"
}
