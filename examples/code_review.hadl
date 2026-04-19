workflow code_review() -> String {
    let diff = ask "Paste the git diff to review:"
    let files: Schema = gen "Extract the list of changed file paths from this diff: `diff`"
    for file in files {
        let review: String = gen "Review changes to `file` in this diff: `diff`"
        say "Review for `file`: `review`"
    }
    gen "Summarize the overall review of all files"
}
