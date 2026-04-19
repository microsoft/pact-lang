workflow live_demo() -> String {
    let topic = ask "What should we demo today?"
    let outline: String = gen "Create a demo outline for: `topic`"
    say "Here's the plan:\n`outline`"

    var step = 1
    var done: Bool = false
    while (done != true) {
        let action: String = gen "What should we do for step `step` of the demo?"
        let result: String = gen "Execute demo step: `action`"
        say "Step `step` result: `result`"
        step = js step + 1
        done = gen "Are we done with the demo? Answer true or false"
    }
    gen "Summarize the demo results"
}
