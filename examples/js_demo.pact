// Example demonstrating JavaScript interop
// js expressions can access Pact variables and return values

workflow js_demo() -> Number {
    let x: Number = js 2 + 3
    let name = ask "What is your name?"
    let greeting: String = js "Hello, " + name + "!"
    say "JS says: `greeting`"
    let result: Number = js x * 10
    result
}
