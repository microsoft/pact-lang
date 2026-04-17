#[cfg(test)]
mod edge_case_tests {
    use crate::parse_program;

    #[test]
    fn test_empty_workflow_body() {
        let src = r#"
workflow empty() -> String {
    ""
}
"#;
        assert!(parse_program(src).is_ok());
    }

    #[test]
    fn test_multiline_tool_as() {
        // This should FAIL - "as" on new line won't be parsed as part of tool_expr
        let src = r#"
workflow multiline() -> String {
    tool "part one"
    as "part two"
}
"#;
        let result = parse_program(src);
        println!("Multi-line tool...as result: {:?}", result);
    }

    #[test]
    fn test_js_inline_with_newline() {
        // Inline js (without braces) still stops at NEWLINE
        let src = r#"
workflow js_multiline() -> Number {
    let x = js 2 +
    3
    x
}
"#;
        let result = parse_program(src);
        println!("JS with newline result: {:?}", result);
    }

    #[test]
    fn test_semicolon_separator() {
        let src = r#"
workflow semicolon() -> String {
    let x = "a"; let y = "b"; x
}
"#;
        assert!(parse_program(src).is_ok());
    }

    #[test]
    fn test_comparison_chains() {
        let src = r#"
workflow chains() -> Bool {
    1 < 2 < 3
}
"#;
        let result = parse_program(src);
        println!("Comparison chains result: {:?}", result);
    }

    #[test]
    fn test_equals_vs_double_equals() {
        let src = r#"
workflow test() -> Bool {
    let x = 5
    x = 10
    x == 10
}
"#;
        assert!(parse_program(src).is_ok());
    }
}
