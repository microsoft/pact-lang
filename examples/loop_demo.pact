workflow loop_demo() -> String {
    var cont: Bool = true
    var last_result = ""
    while (cont) {
        let text = ask "Enter some text to transform:"
        last_result = gen "Transform this text creatively: `text`"
        say "Result: `last_result`"
        cont = gen "Does the user want to continue? Answer true or false"
    }
    last_result
}
