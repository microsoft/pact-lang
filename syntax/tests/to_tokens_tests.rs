//! Unit tests for `ToTokens` implementations on all AST types.
//!
//! Strategy: parse HADL source into AST via `syn::parse_str`, convert to
//! tokens via `quote::quote!`, and verify the output contains expected
//! Rust constructor paths (e.g., `::syntax::Expr::StringLit`).

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse_str;

use syntax::*;

/// Convert an AST node to its token representation and return as a string.
/// Normalizes whitespace around `::` for easy assertion matching.
fn tokens_str<T: quote::ToTokens>(node: &T) -> String {
    let mut ts = TokenStream::new();
    node.to_tokens(&mut ts);
    // proc_macro2 inserts spaces: `:: syntax :: Type :: Unit`
    // Normalize to `::syntax::Type::Unit` for readable assertions.
    ts.to_string()
        .replace(" :: ", "::")
        .replace(":: ", "::")
}

/// Parse a full HADL program from source.
fn parse_program(src: &str) -> Program {
    parse_str(src).expect("parse failed")
}

/// Parse the body expression from a simple workflow.
fn parse_expr(src: &str) -> Expr {
    let prog = parse_program(&format!(r#"workflow f() -> String {{ {src} }}"#));
    match &prog.declarations[0] {
        Declaration::Workflow(w) => w.body.clone(),
        _ => panic!("expected workflow"),
    }
}

/// Parse a Type from a workflow return type position.
fn parse_type(src: &str) -> Type {
    let prog = parse_program(&format!(r#"workflow f() -> {src} {{ "x" }}"#));
    match &prog.declarations[0] {
        Declaration::Workflow(w) => w.ret_type.clone(),
        _ => panic!("expected workflow"),
    }
}

// ===========================================================================
// Ident, LitStr
// ===========================================================================

#[test]
fn tt_ident() {
    let prog = parse_program(r#"workflow hello() -> String { "x" }"#);
    let wf = match &prog.declarations[0] {
        Declaration::Workflow(w) => w,
        _ => panic!("expected workflow"),
    };
    let s = tokens_str(&wf.name);
    assert!(s.contains("::syntax::Ident"));
    assert!(s.contains(r#""hello""#));
}

#[test]
fn tt_lit_str() {
    let expr = parse_expr(r#""hello world""#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::StringLit"));
    assert!(s.contains("::syntax::LitStr"));
    assert!(s.contains(r#""hello world""#));
}

// ===========================================================================
// Type
// ===========================================================================

#[test]
fn tt_type_primitives() {
    for (src, expected) in [
        ("String", "::syntax::Type::String"),
        ("Size", "::syntax::Type::Size"),
        ("Bool", "::syntax::Type::Bool"),
        ("Schema", "::syntax::Type::Schema"),
    ] {
        let ty = parse_type(src);
        let s = tokens_str(&ty);
        assert!(s.contains(expected), "Type {src} should contain {expected}, got: {s}");
    }
}

#[test]
fn tt_type_unit() {
    let ty = parse_type("()");
    let s = tokens_str(&ty);
    assert!(s.contains("::syntax::Type::Unit"));
}

#[test]
fn tt_type_array() {
    let ty = parse_type("[String]");
    let s = tokens_str(&ty);
    assert!(s.contains("::syntax::Type::Array"));
    assert!(s.contains("::syntax::Type::String"));
}

#[test]
fn tt_type_record() {
    let ty = parse_type("{ name: String, age: Size }");
    let s = tokens_str(&ty);
    assert!(s.contains("::syntax::Type::Record"));
    assert!(s.contains(r#""name""#));
    assert!(s.contains(r#""age""#));
    assert!(s.contains("::syntax::Type::String"));
    assert!(s.contains("::syntax::Type::Size"));
}

#[test]
fn tt_type_named() {
    let prog = parse_program(r#"
        type Foo = { x: String }
        workflow f() -> Foo { { x = "hi" } }
    "#);
    let wf = match &prog.declarations[1] {
        Declaration::Workflow(w) => w,
        _ => panic!("expected workflow"),
    };
    let s = tokens_str(&wf.ret_type);
    assert!(s.contains("::syntax::Type::Named"));
    assert!(s.contains(r#""Foo""#));
}

#[test]
fn tt_type_arrow() {
    // Arrow types appear in workflow_type() during typechecking, but we can
    // construct one manually and test ToTokens.
    let ty = Type::Arrow(Box::new(Type::String), Box::new(Type::Bool));
    let s = tokens_str(&ty);
    assert!(s.contains("::syntax::Type::Arrow"));
    assert!(s.contains("::syntax::Type::String"));
    assert!(s.contains("::syntax::Type::Bool"));
}

// ===========================================================================
// Expr — literals
// ===========================================================================

#[test]
fn tt_expr_string_lit() {
    let expr = parse_expr(r#""hello""#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::StringLit"));
    assert!(s.contains(r#""hello""#));
}

#[test]
fn tt_expr_size_lit() {
    let expr = parse_expr("42");
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::SizeLit"));
    assert!(s.contains("42u64"));
}

#[test]
fn tt_expr_bool_lit() {
    let expr = parse_expr("true");
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::BoolLit"));
    assert!(s.contains("true"));
}

// ===========================================================================
// Expr — bindings & control flow
// ===========================================================================

#[test]
fn tt_expr_let() {
    let expr = parse_expr(r#"let x = "hi""#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::Let"));
    assert!(s.contains(r#""x""#));
    assert!(s.contains("mutable : false"));
}

#[test]
fn tt_expr_let_typed() {
    let expr = parse_expr(r#"let x: String = "hi""#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::Let"));
    assert!(s.contains("Some"));
    assert!(s.contains("::syntax::Type::String"));
}

#[test]
fn tt_expr_var_mutable() {
    let expr = parse_expr(r#"var x = "hi""#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::Let"));
    assert!(s.contains("mutable : true"));
}

#[test]
fn tt_expr_assign() {
    // Need Seq context for assign to parse
    let prog = parse_program(r#"
        workflow f() -> String {
            var x = "a"
            x = "b"
            x
        }
    "#);
    let body = match &prog.declarations[0] {
        Declaration::Workflow(w) => &w.body,
        _ => panic!("expected workflow"),
    };
    let s = tokens_str(body);
    assert!(s.contains("::syntax::Expr::Assign"));
}

#[test]
fn tt_expr_if_else() {
    let expr = parse_expr(r#"if (true) { "yes" } else { "no" }"#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::If"));
    assert!(s.contains("Some"), "should have else_body = Some(...)");
}

#[test]
fn tt_expr_if_no_else() {
    let prog = parse_program(r#"
        workflow f() -> String {
            if (true) { "yes" }
            "done"
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::If"));
    assert!(s.contains("None"), "should have else_body = None");
}

#[test]
fn tt_expr_while() {
    let expr = parse_expr(r#"while (true) { "loop" }"#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::While"));
}

#[test]
fn tt_expr_for() {
    let prog = parse_program(r#"
        workflow f() -> [String] {
            let items = ["a", "b"]
            for x in items { x }
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::For"));
    assert!(s.contains(r#""x""#));
}

// ===========================================================================
// Expr — concurrency
// ===========================================================================

#[test]
fn tt_expr_await() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let h = tool "do something"
            await h
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::Await"));
}

// ===========================================================================
// Expr — prompts
// ===========================================================================

#[test]
fn tt_expr_user() {
    let expr = parse_expr(r#"user "What is your name?""#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::User"));
    assert!(s.contains("::syntax::Prompt::Lit"));
}

#[test]
fn tt_expr_tool() {
    let expr = parse_expr(r#"tool "do something""#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::Tool"));
    assert!(s.contains("::syntax::Prompt::Lit"));
}

#[test]
fn tt_expr_agent() {
    let expr = parse_expr(r#"agent "think about this""#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::Agent"));
    assert!(s.contains("::syntax::Prompt::Lit"));
}

#[test]
fn tt_prompt_lit() {
    let prompt = Prompt::Lit(LitStr {
        value: "hello {name}".to_string(),
        span: proc_macro2::Span::call_site(),
    });
    let s = tokens_str(&prompt);
    assert!(s.contains("::syntax::Prompt::Lit"));
    assert!(s.contains("hello {name}"));
}

// ===========================================================================
// Expr — data constructors
// ===========================================================================

#[test]
fn tt_expr_array() {
    let expr = parse_expr(r#"[1, 2, 3]"#);
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::Array"));
    assert!(s.contains("::syntax::Expr::SizeLit"));
}

#[test]
fn tt_expr_record() {
    let prog = parse_program(r#"
        workflow f() -> { name: String } {
            { name = "Alice" }
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::Record"));
    assert!(s.contains("::syntax::FieldInit"));
    assert!(s.contains(r#""name""#));
}

#[test]
fn tt_expr_record_update() {
    let prog = parse_program(r#"
        workflow f() -> { name: String, age: Size } {
            let r = { name = "Alice", age = 30 }
            { r | name = "Bob" }
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::RecordUpdate"));
}

// ===========================================================================
// Expr — operators
// ===========================================================================

#[test]
fn tt_expr_eq_neq() {
    let expr = parse_expr("1 == 1");
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::Eq"));

    let expr = parse_expr("1 != 2");
    let s = tokens_str(&expr);
    assert!(s.contains("::syntax::Expr::NotEq"));
}

#[test]
fn tt_expr_ordering() {
    for (src, expected) in [
        ("1 < 2", "::syntax::Expr::Lt"),
        ("1 <= 2", "::syntax::Expr::Le"),
        ("2 > 1", "::syntax::Expr::Gt"),
        ("2 >= 1", "::syntax::Expr::Ge"),
    ] {
        let expr = parse_expr(src);
        let s = tokens_str(&expr);
        assert!(s.contains(expected), "{src} should produce {expected}, got: {s}");
    }
}

#[test]
fn tt_expr_index() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            let arr = [10, 20]
            arr[0]
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::Index"));
}

#[test]
fn tt_expr_field_access() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let r = { name = "Alice" }
            r.name
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::FieldAccess"));
    assert!(s.contains(r#""name""#));
}

// ===========================================================================
// Expr — names & sequencing
// ===========================================================================

#[test]
fn tt_expr_var_ref() {
    let prog = parse_program(r#"
        workflow f() -> String {
            let x = "hi"
            x
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::Var"));
}

#[test]
fn tt_expr_seq() {
    let prog = parse_program(r#"
        workflow f() -> Size {
            "ignored"
            42
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Expr::Seq"));
}

// ===========================================================================
// Composite: FieldInit, Param
// ===========================================================================

#[test]
fn tt_field_init() {
    let fi = FieldInit {
        name: Ident { name: "x".to_string(), span: proc_macro2::Span::call_site() },
        value: Expr::SizeLit { value: 1, span: proc_macro2::Span::call_site() },
    };
    let s = tokens_str(&fi);
    assert!(s.contains("::syntax::FieldInit"));
    assert!(s.contains(r#""x""#));
}

#[test]
fn tt_param() {
    let p = Param {
        name: Ident { name: "x".to_string(), span: proc_macro2::Span::call_site() },
        ty: Type::String,
    };
    let s = tokens_str(&p);
    assert!(s.contains("::syntax::Param"));
    assert!(s.contains(r#""x""#));
    assert!(s.contains("::syntax::Type::String"));
}

// ===========================================================================
// Declarations
// ===========================================================================

#[test]
fn tt_type_decl() {
    let prog = parse_program(r#"
        type Foo = { x: String }
        workflow f() -> Foo { { x = "hi" } }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Declaration::Type"));
    assert!(s.contains("::syntax::TypeDecl"));
    assert!(s.contains(r#""Foo""#));
}

#[test]
fn tt_workflow_decl() {
    let prog = parse_program(r#"workflow greet(name: String) -> String { user "hello" }"#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::WorkflowDecl"));
    assert!(s.contains(r#""greet""#));
    assert!(s.contains("::syntax::Param"));
}

#[test]
fn tt_declaration_variants() {
    let prog = parse_program(r#"
        type T = String
        workflow f() -> T { "x" }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Declaration::Type"));
    assert!(s.contains("::syntax::Declaration::Workflow"));
}

#[test]
fn tt_program() {
    let prog = parse_program(r#"
        type Person = { name: String, age: Size }
        workflow greet(name: String) -> String {
            let greeting = tool "Hello {name}"
            user "Your greeting: {greeting}"
        }
    "#);
    let s = tokens_str(&prog);
    assert!(s.contains("::syntax::Program"));
    assert!(s.contains("declarations"));
    assert!(s.contains("::syntax::Declaration::Type"));
    assert!(s.contains("::syntax::Declaration::Workflow"));
}

// ===========================================================================
// Token output is non-empty for every variant
// ===========================================================================

#[test]
fn tt_all_nonempty() {
    // Ensure every ToTokens impl produces non-empty output.
    let prog = parse_program(r#"
        type Foo = { x: String }
        workflow f(a: String) -> Foo {
            let b = "hi"
            var c = 42
            c = 0
            if (true) { "yes" } else { "no" }
            while (false) { "loop" }
            for x in [1, 2] { x }
            let h = tool "do it"
            await h
            user "prompt"
            tool "desc"
            agent "inst"
            { x = "val" }
            let r = { x = "old" }
            { r | x = "new" }
            1 == 1
            1 != 2
            1 < 2
            1 <= 2
            2 > 1
            2 >= 1
            let arr = [1, 2]
            arr[0]
            r.x
            b
        }
    "#);
    let ts = quote! { #prog };
    assert!(!ts.is_empty(), "Program tokens should not be empty");
}
