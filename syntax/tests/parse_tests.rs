use syntax::*;

fn parse_program(input: &str) -> syn::Result<Program> {
    syn::parse_str(input)
}

fn parse_expr(input: &str) -> syn::Result<Expr> {
    syn::parse_str(input)
}

// =========================================================================
// Antiquotation integration tests
// =========================================================================

#[test]
fn antiquote_user_ident() {
    let expr = parse_expr("user # prompt").unwrap();
    assert!(matches!(expr, Expr::User(Prompt::Antiquote(_))));
}

#[test]
fn antiquote_tool_method_call() {
    let expr = parse_expr("tool # obj.method()").unwrap();
    assert!(matches!(expr, Expr::Tool { prompt: Prompt::Antiquote(_), .. }));
}

#[test]
fn antiquote_agent_ident() {
    let expr = parse_expr("agent # prompt_fn").unwrap();
    assert!(matches!(expr, Expr::Agent { prompt: Prompt::Antiquote(_), .. }));
}

#[test]
fn antiquote_tool_format() {
    let expr = parse_expr(r#"tool # (format!("hello {}", name))"#).unwrap();
    assert!(matches!(expr, Expr::Tool { prompt: Prompt::Antiquote(_), .. }));
}

#[test]
fn antiquote_tool_path() {
    let expr = parse_expr("tool # config::DEFAULT_PROMPT").unwrap();
    assert!(matches!(expr, Expr::Tool { prompt: Prompt::Antiquote(_), .. }));
}

#[test]
fn antiquote_in_workflow() {
    let prog = parse_program(
        r#"
        workflow demo(name: String) -> String {
            let greeting = tool # make_greeting ;
            user # farewell_msg
        }
    "#,
    )
    .unwrap();
    assert_eq!(prog.declarations.len(), 1);
    if let Declaration::Workflow(w) = &prog.declarations[0] {
        if let Expr::Seq(exprs) = &w.body {
            assert_eq!(exprs.len(), 2);
            if let Expr::Let { value, .. } = &exprs[0] {
                assert!(matches!(**value, Expr::Tool { prompt: Prompt::Antiquote(_), .. }));
            } else {
                panic!("expected let");
            }
            assert!(matches!(exprs[1], Expr::User(Prompt::Antiquote(_))));
        } else {
            panic!("expected seq");
        }
    } else {
        panic!("expected workflow");
    }
}

#[test]
fn antiquote_in_while() {
    let prog = parse_program(
        r#"
        workflow demo() -> String {
            while (feedback != "yes") {
                let request = user # prompt_fn ;
                let schema = tool "Create schema for: {request}" ;
                let feedback = user "Does this look ok?"
            }
        }
    "#,
    )
    .unwrap();
    if let Declaration::Workflow(w) = &prog.declarations[0] {
        if let Expr::While { body, .. } = &w.body {
            if let Expr::Seq(exprs) = body.as_ref() {
                assert_eq!(exprs.len(), 3);
                if let Expr::Let { value, .. } = &exprs[0] {
                    assert!(matches!(**value, Expr::User(Prompt::Antiquote(_))));
                } else {
                    panic!("expected let with antiquote");
                }
            } else {
                panic!("expected seq in while body");
            }
        } else {
            panic!("expected while");
        }
    } else {
        panic!("expected workflow");
    }
}

// =========================================================================
// Literal prompts still work
// =========================================================================

#[test]
fn literal_user_still_works() {
    let expr = parse_expr(r#"user "What is your name?""#).unwrap();
    if let Expr::User(Prompt::Lit(lit)) = expr {
        assert_eq!(lit.value, "What is your name?");
    } else {
        panic!("expected literal prompt");
    }
}

#[test]
fn literal_tool_still_works() {
    let expr = parse_expr(r#"tool "Summarize {content}""#).unwrap();
    assert!(matches!(expr, Expr::Tool { prompt: Prompt::Lit(_), .. }));
}

// =========================================================================
// Error cases
// =========================================================================

#[test]
fn error_hash_without_expr() {
    let result = parse_expr("user #");
    assert!(result.is_err());
}
