use syntax::*;

fn p(input: &str) -> syn::Result<Program> { syn::parse_str(input) }
fn e(input: &str) -> syn::Result<Expr> { syn::parse_str(input) }

// 1. record update where value is a tool call: { plan | tasks = tool "..." }
#[test]
fn record_update_tool_value() {
    let expr = e(r#"{ plan | tasks = tool "update" }"#).unwrap();
    assert!(matches!(expr, Expr::RecordUpdate { .. }));
}

// 2. comparing expr to empty array: result.subtasks != []
#[test]
fn compare_field_to_empty_array() {
    let expr = e("result.subtasks != []").unwrap();
    assert!(matches!(expr, Expr::NotEq(_, _)));
}

// 3. comparing expr == true (where true is a bool literal, not string)
#[test]
fn compare_eq_true() {
    let expr = e("approved == true").unwrap();
    assert!(matches!(expr, Expr::Eq(_, _)));
}

// 4. var with named type: var comments: [ReviewComment] = []
#[test]
fn var_named_array_type() {
    let expr = e("var comments: [ReviewComment] = []").unwrap();
    if let Expr::Let { ty, mutable, .. } = expr {
        assert!(mutable);
        assert!(matches!(ty, Some(Type::Array(_))));
    } else { panic!("expected let"); }
}

// 5. nested for loops with inner assignment
#[test]
fn nested_for_with_assign() {
    let expr = e(r#"
        for file in files {
            for comment in review {
                comments = tool "append"
            }
        }
    "#).unwrap();
    assert!(matches!(expr, Expr::For { .. }));
}

// 6. void user (user as statement in a seq, not bound to let)
#[test]
fn void_user_in_seq() {
    let expr = e(r#"user "Working on: {task}" ; let x = tool "do it""#).unwrap();
    if let Expr::Seq(exprs) = expr {
        assert_eq!(exprs.len(), 2);
        assert!(matches!(exprs[0], Expr::User(_)));
    } else { panic!("expected seq"); }
}

// 7. bare variable as final expr in workflow body
#[test]
fn bare_var_return() {
    let prog = p(r#"workflow f() -> String { var x = tool "a" ; x }"#).unwrap();
    if let Declaration::Workflow(w) = &prog.declarations[0] {
        if let Expr::Seq(exprs) = &w.body {
            assert!(matches!(exprs.last().unwrap(), Expr::Var(_)));
        } else { panic!("expected seq"); }
    } else { panic!("expected wf"); }
}

// 8. chained field access: task.title, result.completed
#[test]
fn chained_field_in_prompt() {
    // field access is parsed, interpolation in string is stored as-is
    let expr = e(r#"user "Title: {task.title}""#).unwrap();
    assert!(matches!(expr, Expr::User(Prompt::Lit(_))));
}

// 9. let with type annotation: let result: ImplResult = tool "..."
#[test]
fn let_with_named_type() {
    let expr = e(r#"let result: ImplResult = tool "go""#).unwrap();
    if let Expr::Let { ty, .. } = expr {
        assert!(matches!(ty, Some(Type::Named(_))));
    } else { panic!("expected let"); }
}

// 10. assignment as inner expr of if-then body (not in seq)
#[test]
fn assign_inside_if_body() {
    let expr = e(r#"if (x == true) { y = tool "update" }"#).unwrap();
    if let Expr::If { then_body, .. } = expr {
        assert!(matches!(*then_body, Expr::Assign { .. }));
    } else { panic!("expected if"); }
}

// 11. record update where value is itself a nested expression
#[test]
fn record_update_nested_tool_value() {
    let expr = e(r#"{ plan | tasks = tool "update tasks in: {plan.tasks}" }"#).unwrap();
    if let Expr::RecordUpdate { updates, .. } = expr {
        assert_eq!(updates.len(), 1);
        assert!(matches!(updates[0].value, Expr::Tool { .. }));
    } else { panic!("expected record update"); }
}

// 12. semicolon after while/if in a seq (ralph uses `};` pattern)
#[test]
fn if_followed_by_semicolon_and_more() {
    let expr = e(r#"if (x == true) { user "hi" } ; tool "next""#).unwrap();
    if let Expr::Seq(exprs) = expr {
        assert_eq!(exprs.len(), 2);
        assert!(matches!(exprs[0], Expr::If { .. }));
    } else { panic!("expected seq"); }
}

fn main() {}
