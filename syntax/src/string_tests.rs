#[cfg(test)]
mod string_tests {
    use crate::parse_program;

    #[test]
    fn test_escape_sequences() {
        let src = r#"
workflow test() -> String {
    ask "Line 1\nLine 2"
}
"#;
        match parse_program(src) {
            Ok(_) => println!("✓ Newline escape"),
            Err(e) => println!("✗ Newline escape: {}", e),
        }
    }

    #[test]
    fn test_quote_escape() {
        let src = r#"
workflow test() -> String {
    ask "He said \"hello\""
}
"#;
        match parse_program(src) {
            Ok(_) => println!("✓ Quote escape"),
            Err(e) => println!("✗ Quote escape: {}", e),
        }
    }

    #[test]
    fn test_comments() {
        let src = r#"
// Top level comment
workflow test() -> String {
    // Another comment
    ask "test" // inline comment
}
"#;
        match parse_program(src) {
            Ok(_) => println!("✓ Comments parsed"),
            Err(e) => println!("✗ Comments: {}", e),
        }
    }
}
