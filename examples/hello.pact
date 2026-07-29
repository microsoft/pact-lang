workflow hello() -> String {
    let name = ask "What is your name?"
    let greeting: String = gen "Generate a warm, personalized greeting for `name`"
    say "Here you go: `greeting`"
    greeting
}
