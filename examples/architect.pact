workflow architect() -> String {
    let request = ask "What kind of workflow do you want to create?"
    var approved: Bool = false
    var wf: String = gen "Generate a Pact workflow for: `request`"
    while (approved != true) {
        let feedback = ask "Does this look ok? (yes to save, or provide feedback)\n`wf`"
        approved = gen "Did the user approve? `feedback`"
        if (approved != true) {
            wf = gen "Revise the workflow based on feedback: `feedback`"
        }
    }
    let save_path = ask "Where to save? (e.g., ./my-workflow.json)"
    gen "Save workflow to: `save_path`"
}
