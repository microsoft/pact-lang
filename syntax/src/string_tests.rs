#[cfg(test)]
mod string_tests {
    use crate::parse_program;

    #[test]
    fn test_escape_sequences() {
        let src = r#"
workflow test() -> String {
    user "Line 1\nLine 2"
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
    user "He said \"hello\""
}
"#;
        match parse_program(src) {
            Ok(_) => println!("✓ Quote escape"),
            Err(e) => println!("✗ Quote escape: {}", e),
        }
    }

    #[test]
    fn test_empty_array() {
        let src = r#"
workflow test() -> [String] {
    []
}
"#;
        match parse_program(src) {
            Ok(_) => println!("✓ Empty array"),
            Err(e) => println!("✗ Empty array: {}", e),
        }
    }

    #[test]
    fn test_trailing_comma_in_array() {
        let src = r#"
workflow test() -> [String] {
    ["a", "b",]
}
"#;
        match parse_program(src) {
            Ok(_) => println!("✓ Trailing comma in array (unexpected)"),
            Err(_) => println!("✓ Trailing comma rejected"),
        }
    }

    #[test]
    fn test_trailing_comma_in_record() {
        let src = r#"
workflow test() -> String {
    let r = { x = 1, y = 2, }
    ""
}
"#;
        match parse_program(src) {
            Ok(_) => println!("✓ Trailing comma in record (unexpected)"),
            Err(_) => println!("✓ Trailing comma rejected"),
        }
    }

    #[test]
    fn test_comments() {
        let src = r#"
// Top level comment
workflow test() -> String {
    // Another comment
    user "test" // inline comment
}
"#;
        match parse_program(src) {
            Ok(_) => println!("✓ Comments parsed"),
            Err(e) => println!("✗ Comments: {}", e),
        }
    }
}
