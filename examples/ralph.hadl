type Requirement = Schema

workflow ralph() -> String {
    let request = ask "What do you want to build?"
    let requirements: Schema = gen "Break down into requirements: `request`" as "planner"
    for req in requirements {
        let impl_result: String = gen "Implement: `req.title` - `req.description`" as "implementer"
        say "Implemented `req.title`: `impl_result`"
    }
    gen "Summarize everything that was accomplished" as "summarizer"
}
