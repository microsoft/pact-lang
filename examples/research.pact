workflow research() -> String {
    let topic = ask "What topic should we research?"
    let queries: Schema = gen "Generate 3 search queries for: `topic`"
    for query in queries {
        let result: String = gen "Search and summarize: `query`"
        say "Found: `result`"
    }
    let synthesis: String = gen "Synthesize all findings into a coherent summary about: `topic`"
    say "Research complete!\n`synthesis`"
    synthesis
}
