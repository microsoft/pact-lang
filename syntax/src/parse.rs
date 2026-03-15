use syn::parse::{Parse, ParseStream};
use syn::{Result, Token};

use crate::ast::*;
use crate::keywords as kw;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn parse_ident(input: ParseStream) -> Result<Ident> {
    let ident: syn::Ident = input.parse()?;
    Ok(Ident {
        name: ident.to_string(),
        span: ident.span(),
    })
}

fn parse_lit_str(input: ParseStream) -> Result<LitStr> {
    let lit: syn::LitStr = input.parse()?;
    Ok(LitStr {
        value: lit.value(),
        span: lit.span(),
    })
}

fn parse_prompt(input: ParseStream) -> Result<Prompt> {
    if input.peek(Token![#]) {
        input.parse::<Token![#]>()?;
        let expr: syn::Expr = input.parse()?;
        Ok(Prompt::Antiquote(expr))
    } else {
        Ok(Prompt::Lit(parse_lit_str(input)?))
    }
}

/// Parse an optional `as "name"` principal annotation after a tool/agent prompt.
fn parse_principal(input: ParseStream) -> Result<Option<LitStr>> {
    if input.peek(Token![as]) {
        input.parse::<Token![as]>()?;
        Ok(Some(parse_lit_str(input)?))
    } else {
        Ok(None)
    }
}

// ---------------------------------------------------------------------------
// Program
// ---------------------------------------------------------------------------

impl Parse for Program {
    fn parse(input: ParseStream) -> Result<Self> {
        let mut declarations = Vec::new();
        while !input.is_empty() {
            declarations.push(input.parse::<Declaration>()?);
        }
        Ok(Program { declarations })
    }
}

// ---------------------------------------------------------------------------
// Declaration
// ---------------------------------------------------------------------------

impl Parse for Declaration {
    fn parse(input: ParseStream) -> Result<Self> {
        if input.peek(kw::workflow) {
            Ok(Declaration::Workflow(input.parse()?))
        } else if input.peek(Token![type]) {
            Ok(Declaration::Type(input.parse()?))
        } else {
            Err(input.error("expected `workflow` or `type` declaration"))
        }
    }
}

impl Parse for WorkflowDecl {
    fn parse(input: ParseStream) -> Result<Self> {
        input.parse::<kw::workflow>()?;
        let name = parse_ident(input)?;

        let params_content;
        syn::parenthesized!(params_content in input);
        let params = params_content
            .parse_terminated(Param::parse, Token![,])?
            .into_iter()
            .collect();

        input.parse::<Token![->]>()?;
        let ret_type = input.parse::<Type>()?;

        let body_content;
        syn::braced!(body_content in input);
        let body = parse_expr_seq(&body_content)?;

        Ok(WorkflowDecl {
            name,
            params,
            ret_type,
            body,
        })
    }
}

impl Parse for TypeDecl {
    fn parse(input: ParseStream) -> Result<Self> {
        input.parse::<Token![type]>()?;
        let name = parse_ident(input)?;
        input.parse::<Token![=]>()?;
        let ty = input.parse::<Type>()?;
        Ok(TypeDecl { name, ty })
    }
}

impl Parse for Param {
    fn parse(input: ParseStream) -> Result<Self> {
        let name = parse_ident(input)?;
        input.parse::<Token![:]>()?;
        let ty = input.parse::<Type>()?;
        Ok(Param { name, ty })
    }
}

// ---------------------------------------------------------------------------
// Type
// ---------------------------------------------------------------------------

impl Parse for Type {
    fn parse(input: ParseStream) -> Result<Self> {
        // Array: `[T]`
        if input.peek(syn::token::Bracket) {
            let content;
            syn::bracketed!(content in input);
            let inner = content.parse::<Type>()?;
            return Ok(Type::Array(Box::new(inner)));
        }

        // Arrow: `(T -> T)` or Unit: `()`
        if input.peek(syn::token::Paren) {
            let content;
            syn::parenthesized!(content in input);
            if content.is_empty() {
                return Ok(Type::Unit);
            }
            let lhs = content.parse::<Type>()?;
            content.parse::<Token![->]>()?;
            let rhs = content.parse::<Type>()?;
            return Ok(Type::Arrow(Box::new(lhs), Box::new(rhs)));
        }

        // Record: `{ name: T, ... }`
        if input.peek(syn::token::Brace) {
            let content;
            syn::braced!(content in input);
            let fields = content
                .parse_terminated(Field::parse, Token![,])?
                .into_iter()
                .collect();
            return Ok(Type::Record(fields));
        }

        // Ident-based types
        let ident: syn::Ident = input.parse()?;
        match ident.to_string().as_str() {
            "String" => Ok(Type::String),
            "Size" => Ok(Type::Size),
            "Bool" => Ok(Type::Bool),
            "Schema" => Ok(Type::Schema),
            _ => Ok(Type::Named(Ident {
                name: ident.to_string(),
                span: ident.span(),
            })),
        }
    }
}

impl Parse for Field {
    fn parse(input: ParseStream) -> Result<Self> {
        let name = parse_ident(input)?;
        input.parse::<Token![:]>()?;
        let ty = input.parse::<Type>()?;
        Ok(Field { name, ty })
    }
}

// ---------------------------------------------------------------------------
// Expression parsing
// ---------------------------------------------------------------------------

/// Parse a sequence of expressions separated by `;` or newlines.
/// Returns `Seq` if multiple, or the single expression if only one.
pub fn parse_expr_seq(input: ParseStream) -> Result<Expr> {
    let mut exprs = Vec::new();
    let mut prev_start_line = input.span().start().line;
    exprs.push(parse_expr(input)?);

    loop {
        // Explicit semicolon separator
        if input.peek(Token![;]) {
            input.parse::<Token![;]>()?;
            if input.is_empty() {
                break;
            }
            prev_start_line = input.span().start().line;
            exprs.push(parse_expr(input)?);
            continue;
        }

        // End of input
        if input.is_empty() {
            break;
        }

        // Implicit newline separator: next token is on a later line
        let next_line = input.span().start().line;
        if next_line > prev_start_line {
            prev_start_line = next_line;
            exprs.push(parse_expr(input)?);
            continue;
        }

        break;
    }

    if exprs.len() == 1 {
        Ok(exprs.pop().unwrap())
    } else {
        Ok(Expr::Seq(exprs))
    }
}

/// Parse a single expression (without `;` sequencing).
/// Handles assignment (`name = expr`) and comparison operators.
fn parse_expr(input: ParseStream) -> Result<Expr> {
    let lhs = parse_postfix(input)?;

    // Assignment: `name = expr` (only when lhs is a variable and next is `=` not `==`)
    if input.peek(Token![=]) && !input.peek(Token![==]) {
        if let Expr::Var(target) = lhs {
            input.parse::<Token![=]>()?;
            let value = parse_expr(input)?;
            return Ok(Expr::Assign {
                target,
                value: Box::new(value),
            });
        }
        return Err(input.error("assignment target must be a variable"));
    }

    if input.peek(Token![==]) {
        input.parse::<Token![==]>()?;
        let rhs = parse_postfix(input)?;
        Ok(Expr::Eq(Box::new(lhs), Box::new(rhs)))
    } else if input.peek(Token![!=]) {
        input.parse::<Token![!=]>()?;
        let rhs = parse_postfix(input)?;
        Ok(Expr::NotEq(Box::new(lhs), Box::new(rhs)))
    } else if input.peek(Token![<=]) {
        input.parse::<Token![<=]>()?;
        let rhs = parse_postfix(input)?;
        Ok(Expr::Le(Box::new(lhs), Box::new(rhs)))
    } else if input.peek(Token![>=]) {
        input.parse::<Token![>=]>()?;
        let rhs = parse_postfix(input)?;
        Ok(Expr::Ge(Box::new(lhs), Box::new(rhs)))
    } else if input.peek(Token![<]) {
        input.parse::<Token![<]>()?;
        let rhs = parse_postfix(input)?;
        Ok(Expr::Lt(Box::new(lhs), Box::new(rhs)))
    } else if input.peek(Token![>]) {
        input.parse::<Token![>]>()?;
        let rhs = parse_postfix(input)?;
        Ok(Expr::Gt(Box::new(lhs), Box::new(rhs)))
    } else {
        Ok(lhs)
    }
}

/// Parse a primary expression followed by zero or more postfix operators.
fn parse_postfix(input: ParseStream) -> Result<Expr> {
    let mut expr = parse_primary(input)?;

    loop {
        if input.peek(Token![.]) {
            input.parse::<Token![.]>()?;
            let field = parse_ident(input)?;
            expr = Expr::FieldAccess {
                base: Box::new(expr),
                field,
            };
        } else if input.peek(syn::token::Bracket) {
            let content;
            syn::bracketed!(content in input);
            let index = parse_expr_seq(&content)?;
            expr = Expr::Index {
                base: Box::new(expr),
                index: Box::new(index),
            };
        } else {
            break;
        }
    }

    Ok(expr)
}

/// Peek to check if the next tokens look like a record expression `{ ident = ...`.
fn peek_record_expr(input: ParseStream) -> bool {
    if !input.peek(syn::token::Brace) {
        return false;
    }
    let fork = input.fork();
    let Ok(content) = (|| -> Result<syn::parse::ParseBuffer> {
        let content;
        syn::braced!(content in fork);
        Ok(content)
    })() else {
        return false;
    };
    content.peek(syn::Ident) && content.peek2(Token![=])
}

/// Peek to check if the next tokens look like a record update `{ ident | ...`.
fn peek_record_update(input: ParseStream) -> bool {
    if !input.peek(syn::token::Brace) {
        return false;
    }
    let fork = input.fork();
    let Ok(content) = (|| -> Result<syn::parse::ParseBuffer> {
        let content;
        syn::braced!(content in fork);
        Ok(content)
    })() else {
        return false;
    };
    content.peek(syn::Ident) && content.peek2(Token![|])
}

/// Parse a primary expression.
fn parse_primary(input: ParseStream) -> Result<Expr> {
    // `let`
    if input.peek(Token![let]) {
        return parse_let(input, false);
    }

    // `var` (mutable let)
    if input.peek(kw::var) {
        return parse_let(input, true);
    }

    // `for`
    if input.peek(Token![for]) {
        return parse_for(input);
    }

    // `while`
    if input.peek(Token![while]) {
        return parse_while(input);
    }

    // `if`
    if input.peek(Token![if]) {
        return parse_if(input);
    }

    // `await`
    if input.peek(Token![await]) {
        input.parse::<Token![await]>()?;
        let inner = parse_primary(input)?;
        return Ok(Expr::Await(Box::new(inner)));
    }

    // `user`, `tool`, `agent`
    if input.peek(kw::user) {
        input.parse::<kw::user>()?;
        return Ok(Expr::User(parse_prompt(input)?));
    }
    if input.peek(kw::tool) {
        input.parse::<kw::tool>()?;
        let prompt = parse_prompt(input)?;
        let principal = parse_principal(input)?;
        return Ok(Expr::Tool { prompt, principal });
    }
    if input.peek(kw::agent) {
        input.parse::<kw::agent>()?;
        let prompt = parse_prompt(input)?;
        let principal = parse_principal(input)?;
        return Ok(Expr::Agent { prompt, principal });
    }

    // Parenthesized expression: `(expr)` — resolved to inner, no AST node
    if input.peek(syn::token::Paren) {
        let content;
        syn::parenthesized!(content in input);
        return parse_expr_seq(&content);
    }

    // Array expression: `[expr, ...]`
    if input.peek(syn::token::Bracket) {
        let content;
        syn::bracketed!(content in input);
        if content.is_empty() {
            return Ok(Expr::Array(Vec::new()));
        }
        let elems = content
            .parse_terminated(|input| parse_expr(input), Token![,])?
            .into_iter()
            .collect();
        return Ok(Expr::Array(elems));
    }

    // Record expr `{ name = val }` or record update `{ base | name = val }`
    if peek_record_expr(input) {
        return parse_record_expr(input);
    }
    if peek_record_update(input) {
        return parse_record_update(input);
    }

    // String literal
    if input.peek(syn::LitStr) {
        return Ok(Expr::StringLit(parse_lit_str(input)?));
    }

    // Integer literal (Size)
    if input.peek(syn::LitInt) {
        let lit: syn::LitInt = input.parse()?;
        let value: u64 = lit.base10_parse()?;
        return Ok(Expr::SizeLit {
            value,
            span: lit.span(),
        });
    }

    // Bool literal
    if input.peek(syn::LitBool) {
        let lit: syn::LitBool = input.parse()?;
        return Ok(Expr::BoolLit {
            value: lit.value(),
            span: lit.span,
        });
    }

    // Variable reference
    if input.peek(syn::Ident) {
        return Ok(Expr::Var(parse_ident(input)?));
    }

    Err(input.error("expected expression"))
}

// ---------------------------------------------------------------------------
// Expression sub-parsers
// ---------------------------------------------------------------------------

fn parse_let(input: ParseStream, mutable: bool) -> Result<Expr> {
    if mutable {
        input.parse::<kw::var>()?;
    } else {
        input.parse::<Token![let]>()?;
    }
    let name = parse_ident(input)?;
    let ty = if input.peek(Token![:]) {
        input.parse::<Token![:]>()?;
        Some(input.parse::<Type>()?)
    } else {
        None
    };
    input.parse::<Token![=]>()?;
    let value = parse_expr(input)?;
    Ok(Expr::Let {
        name,
        ty,
        value: Box::new(value),
        mutable,
    })
}

fn parse_for(input: ParseStream) -> Result<Expr> {
    input.parse::<Token![for]>()?;
    let item = parse_ident(input)?;
    input.parse::<Token![in]>()?;
    let collection = parse_postfix(input)?;

    let body_content;
    syn::braced!(body_content in input);
    let body = parse_expr_seq(&body_content)?;

    Ok(Expr::For {
        item,
        collection: Box::new(collection),
        body: Box::new(body),
    })
}

fn parse_while(input: ParseStream) -> Result<Expr> {
    input.parse::<Token![while]>()?;

    let cond_content;
    syn::parenthesized!(cond_content in input);
    let cond = parse_expr_seq(&cond_content)?;

    let body_content;
    syn::braced!(body_content in input);
    let body = parse_expr_seq(&body_content)?;

    Ok(Expr::While {
        cond: Box::new(cond),
        body: Box::new(body),
    })
}

fn parse_if(input: ParseStream) -> Result<Expr> {
    input.parse::<Token![if]>()?;

    let cond_content;
    syn::parenthesized!(cond_content in input);
    let cond = parse_expr_seq(&cond_content)?;

    let then_content;
    syn::braced!(then_content in input);
    let then_body = parse_expr_seq(&then_content)?;

    let else_body = if input.peek(Token![else]) {
        input.parse::<Token![else]>()?;
        let else_content;
        syn::braced!(else_content in input);
        Some(Box::new(parse_expr_seq(&else_content)?))
    } else {
        None
    };

    Ok(Expr::If {
        cond: Box::new(cond),
        then_body: Box::new(then_body),
        else_body,
    })
}

fn parse_record_expr(input: ParseStream) -> Result<Expr> {
    let content;
    syn::braced!(content in input);
    let fields = content
        .parse_terminated(FieldInit::parse, Token![,])?
        .into_iter()
        .collect();
    Ok(Expr::Record(fields))
}

fn parse_record_update(input: ParseStream) -> Result<Expr> {
    let content;
    syn::braced!(content in input);

    let base = parse_ident(&content)?;
    let base = Expr::Var(base);
    content.parse::<Token![|]>()?;

    let updates = content
        .parse_terminated(FieldInit::parse, Token![,])?
        .into_iter()
        .collect();

    Ok(Expr::RecordUpdate {
        base: Box::new(base),
        updates,
    })
}

impl Parse for FieldInit {
    fn parse(input: ParseStream) -> Result<Self> {
        let name = parse_ident(input)?;
        input.parse::<Token![=]>()?;
        let value = parse_expr(input)?;
        Ok(FieldInit { name, value })
    }
}

// Also implement Parse for Expr so it can be used with parse_macro_input!
impl Parse for Expr {
    fn parse(input: ParseStream) -> Result<Self> {
        parse_expr_seq(input)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_program(input: &str) -> syn::Result<Program> {
        syn::parse_str(input)
    }

    fn parse_type(input: &str) -> syn::Result<Type> {
        syn::parse_str(input)
    }

    fn parse_expr_test(input: &str) -> syn::Result<Expr> {
        syn::parse_str(input)
    }

    // ========== Types ==========

    #[test]
    fn type_string() {
        assert!(matches!(parse_type("String").unwrap(), Type::String));
    }

    #[test]
    fn type_size() {
        assert!(matches!(parse_type("Size").unwrap(), Type::Size));
    }

    #[test]
    fn type_bool() {
        assert!(matches!(parse_type("Bool").unwrap(), Type::Bool));
    }

    #[test]
    fn type_schema() {
        assert!(matches!(parse_type("Schema").unwrap(), Type::Schema));
    }

    #[test]
    fn type_array() {
        let ty = parse_type("[String]").unwrap();
        assert!(matches!(ty, Type::Array(inner) if matches!(*inner, Type::String)));
    }

    #[test]
    fn type_nested_array() {
        let ty = parse_type("[[Size]]").unwrap();
        if let Type::Array(inner) = ty {
            assert!(matches!(*inner, Type::Array(_)));
        } else {
            panic!("expected nested array");
        }
    }

    #[test]
    fn type_arrow() {
        let ty = parse_type("(String -> Bool)").unwrap();
        if let Type::Arrow(lhs, rhs) = ty {
            assert!(matches!(*lhs, Type::String));
            assert!(matches!(*rhs, Type::Bool));
        } else {
            panic!("expected arrow type");
        }
    }

    #[test]
    fn type_record() {
        let ty = parse_type("{ name: String, age: Size }").unwrap();
        if let Type::Record(fields) = ty {
            assert_eq!(fields.len(), 2);
            assert_eq!(fields[0].name.name, "name");
            assert_eq!(fields[1].name.name, "age");
        } else {
            panic!("expected record type");
        }
    }

    #[test]
    fn type_named() {
        let ty = parse_type("Person").unwrap();
        if let Type::Named(ident) = ty {
            assert_eq!(ident.name, "Person");
        } else {
            panic!("expected named type");
        }
    }

    // ========== Declarations ==========

    #[test]
    fn type_decl_simple() {
        let prog = parse_program("type Name = String").unwrap();
        assert_eq!(prog.declarations.len(), 1);
        if let Declaration::Type(td) = &prog.declarations[0] {
            assert_eq!(td.name.name, "Name");
            assert!(matches!(td.ty, Type::String));
        } else {
            panic!("expected type decl");
        }
    }

    #[test]
    fn type_decl_record() {
        let prog = parse_program("type Person = { name: String, age: Size }").unwrap();
        if let Declaration::Type(td) = &prog.declarations[0] {
            assert!(matches!(td.ty, Type::Record(_)));
        } else {
            panic!("expected type decl");
        }
    }

    #[test]
    fn workflow_no_params() {
        let prog = parse_program(r#"workflow hello() -> String { user "hi" }"#).unwrap();
        if let Declaration::Workflow(w) = &prog.declarations[0] {
            assert_eq!(w.name.name, "hello");
            assert!(w.params.is_empty());
            assert!(matches!(w.ret_type, Type::String));
        } else {
            panic!("expected workflow");
        }
    }

    #[test]
    fn workflow_with_params() {
        let prog = parse_program(
            r#"workflow greet(name: String) -> String { tool "greet {name}" }"#,
        )
        .unwrap();
        if let Declaration::Workflow(w) = &prog.declarations[0] {
            assert_eq!(w.params.len(), 1);
            assert_eq!(w.params[0].name.name, "name");
        } else {
            panic!("expected workflow");
        }
    }

    #[test]
    fn workflow_multi_params() {
        let prog = parse_program(r#"workflow add(a: Size, b: Size) -> Size { a }"#).unwrap();
        if let Declaration::Workflow(w) = &prog.declarations[0] {
            assert_eq!(w.params.len(), 2);
        } else {
            panic!("expected workflow");
        }
    }

    #[test]
    fn program_multiple_decls() {
        let prog = parse_program(
            r#"
            type Person = { name: String, age: Size }
            workflow greet(p: Person) -> String { tool "greet {p}" }
            workflow main() -> String { user "hi" }
        "#,
        )
        .unwrap();
        assert_eq!(prog.declarations.len(), 3);
        assert!(matches!(prog.declarations[0], Declaration::Type(_)));
        assert!(matches!(prog.declarations[1], Declaration::Workflow(_)));
        assert!(matches!(prog.declarations[2], Declaration::Workflow(_)));
    }

    // ========== Literal expressions ==========

    #[test]
    fn expr_string_lit() {
        let expr = parse_expr_test(r#""hello""#).unwrap();
        if let Expr::StringLit(lit) = expr {
            assert_eq!(lit.value, "hello");
        } else {
            panic!("expected string lit");
        }
    }

    #[test]
    fn expr_size_lit() {
        let expr = parse_expr_test("42").unwrap();
        assert!(matches!(expr, Expr::SizeLit { value: 42, .. }));
    }

    #[test]
    fn expr_bool_true() {
        let expr = parse_expr_test("true").unwrap();
        assert!(matches!(expr, Expr::BoolLit { value: true, .. }));
    }

    #[test]
    fn expr_bool_false() {
        let expr = parse_expr_test("false").unwrap();
        assert!(matches!(expr, Expr::BoolLit { value: false, .. }));
    }

    // ========== Prompt expressions ==========

    #[test]
    fn expr_user_lit() {
        let expr = parse_expr_test(r#"user "What is your name?""#).unwrap();
        if let Expr::User(Prompt::Lit(lit)) = expr {
            assert_eq!(lit.value, "What is your name?");
        } else {
            panic!("expected user prompt");
        }
    }

    #[test]
    fn expr_tool_lit() {
        let expr = parse_expr_test(r#"tool "Summarize {text}""#).unwrap();
        assert!(matches!(expr, Expr::Tool { prompt: Prompt::Lit(_), principal: None }));
    }

    #[test]
    fn expr_agent_lit() {
        let expr = parse_expr_test(r#"agent "Classify {input}""#).unwrap();
        assert!(matches!(expr, Expr::Agent { prompt: Prompt::Lit(_), principal: None }));
    }

    #[test]
    fn expr_user_antiquote() {
        let expr = parse_expr_test("user # my_prompt").unwrap();
        assert!(matches!(expr, Expr::User(Prompt::Antiquote(_))));
    }

    #[test]
    fn expr_tool_antiquote() {
        let expr = parse_expr_test(r#"tool # (format!("hi {}", x))"#).unwrap();
        assert!(matches!(expr, Expr::Tool { prompt: Prompt::Antiquote(_), principal: None }));
    }

    #[test]
    fn expr_tool_with_principal() {
        let expr = parse_expr_test(r#"tool "search the web" as "web_searcher""#).unwrap();
        if let Expr::Tool { prompt: Prompt::Lit(lit), principal: Some(p) } = expr {
            assert_eq!(lit.value, "search the web");
            assert_eq!(p.value, "web_searcher");
        } else {
            panic!("expected tool with principal");
        }
    }

    #[test]
    fn expr_agent_with_principal() {
        let expr = parse_expr_test(r#"agent "plan a trip" as "planner""#).unwrap();
        if let Expr::Agent { prompt: Prompt::Lit(lit), principal: Some(p) } = expr {
            assert_eq!(lit.value, "plan a trip");
            assert_eq!(p.value, "planner");
        } else {
            panic!("expected agent with principal");
        }
    }

    #[test]
    fn expr_tool_without_principal() {
        let expr = parse_expr_test(r#"tool "do something""#).unwrap();
        assert!(matches!(expr, Expr::Tool { principal: None, .. }));
    }

    // ========== Control flow ==========

    #[test]
    fn expr_let_simple() {
        let expr = parse_expr_test(r#"let x = user "name""#).unwrap();
        if let Expr::Let { name, ty, .. } = expr {
            assert_eq!(name.name, "x");
            assert!(ty.is_none());
        } else {
            panic!("expected let");
        }
    }

    #[test]
    fn expr_let_typed() {
        let expr = parse_expr_test(r#"let x: String = user "name""#).unwrap();
        if let Expr::Let { name, ty, .. } = expr {
            assert_eq!(name.name, "x");
            assert!(matches!(ty, Some(Type::String)));
        } else {
            panic!("expected let");
        }
    }

    #[test]
    fn expr_for() {
        let expr =
            parse_expr_test(r#"for item in items { tool "process {item}" }"#).unwrap();
        if let Expr::For { item, .. } = expr {
            assert_eq!(item.name, "item");
        } else {
            panic!("expected for");
        }
    }

    #[test]
    fn expr_while() {
        let expr =
            parse_expr_test(r#"while (x != "done") { let x = user "input" }"#).unwrap();
        assert!(matches!(expr, Expr::While { .. }));
    }

    #[test]
    fn expr_if_else() {
        let expr =
            parse_expr_test(r#"if (x == "yes") { tool "a" } else { tool "b" }"#).unwrap();
        assert!(matches!(expr, Expr::If { .. }));
    }

    // ========== Await ==========

    #[test]
    fn expr_await() {
        let expr = parse_expr_test("await handle").unwrap();
        if let Expr::Await(inner) = expr {
            assert!(matches!(*inner, Expr::Var(_)));
        } else {
            panic!("expected await");
        }
    }

    #[test]
    fn expr_await_combo() {
        let expr = parse_expr_test(r#"let h = tool "task" ; await h"#).unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 2);
            assert!(matches!(exprs[0], Expr::Let { .. }));
            assert!(matches!(exprs[1], Expr::Await(_)));
        } else {
            panic!("expected seq");
        }
    }

    // ========== Data constructors ==========

    #[test]
    fn expr_record() {
        let expr = parse_expr_test(r#"{ name = "John", age = 42 }"#).unwrap();
        if let Expr::Record(fields) = expr {
            assert_eq!(fields.len(), 2);
            assert_eq!(fields[0].name.name, "name");
            assert_eq!(fields[1].name.name, "age");
        } else {
            panic!("expected record");
        }
    }

    #[test]
    fn expr_record_update() {
        let expr = parse_expr_test(r#"{ person | name = "Matt" }"#).unwrap();
        if let Expr::RecordUpdate { updates, .. } = expr {
            assert_eq!(updates.len(), 1);
            assert_eq!(updates[0].name.name, "name");
        } else {
            panic!("expected record update");
        }
    }

    #[test]
    fn expr_array() {
        let expr = parse_expr_test("[1, 2, 3]").unwrap();
        if let Expr::Array(elems) = expr {
            assert_eq!(elems.len(), 3);
        } else {
            panic!("expected array");
        }
    }

    #[test]
    fn expr_array_empty() {
        let expr = parse_expr_test("[]").unwrap();
        assert!(matches!(expr, Expr::Array(ref elems) if elems.is_empty()));
    }

    // ========== Operators and access ==========

    #[test]
    fn expr_eq() {
        let expr = parse_expr_test(r#"x == "done""#).unwrap();
        assert!(matches!(expr, Expr::Eq(_, _)));
    }

    #[test]
    fn expr_neq() {
        let expr = parse_expr_test(r#"x != "done""#).unwrap();
        assert!(matches!(expr, Expr::NotEq(_, _)));
    }

    #[test]
    fn expr_lt() {
        let expr = parse_expr_test("x < 10").unwrap();
        assert!(matches!(expr, Expr::Lt(_, _)));
    }

    #[test]
    fn expr_le() {
        let expr = parse_expr_test("x <= 10").unwrap();
        assert!(matches!(expr, Expr::Le(_, _)));
    }

    #[test]
    fn expr_gt() {
        let expr = parse_expr_test("x > 10").unwrap();
        assert!(matches!(expr, Expr::Gt(_, _)));
    }

    #[test]
    fn expr_ge() {
        let expr = parse_expr_test("x >= 10").unwrap();
        assert!(matches!(expr, Expr::Ge(_, _)));
    }

    #[test]
    fn expr_field_access() {
        let expr = parse_expr_test("person.name").unwrap();
        if let Expr::FieldAccess { field, .. } = expr {
            assert_eq!(field.name, "name");
        } else {
            panic!("expected field access");
        }
    }

    #[test]
    fn expr_index() {
        let expr = parse_expr_test("arr[0]").unwrap();
        assert!(matches!(expr, Expr::Index { .. }));
    }

    #[test]
    fn expr_chain() {
        let expr = parse_expr_test("arr[0].name").unwrap();
        if let Expr::FieldAccess { base, field } = expr {
            assert_eq!(field.name, "name");
            assert!(matches!(*base, Expr::Index { .. }));
        } else {
            panic!("expected chained access");
        }
    }

    #[test]
    fn expr_paren_resolves_to_inner() {
        let expr = parse_expr_test(r#"(user "hi")"#).unwrap();
        assert!(matches!(expr, Expr::User(_)));
    }

    // ========== Sequencing ==========

    #[test]
    fn expr_seq_two() {
        let expr = parse_expr_test(r#"let x = user "a" ; tool "b {x}""#).unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 2);
        } else {
            panic!("expected seq");
        }
    }

    #[test]
    fn expr_seq_three() {
        let expr =
            parse_expr_test(r#"let a = user "1" ; let b = tool "2" ; agent "3""#).unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 3);
        } else {
            panic!("expected seq");
        }
    }

    // ========== Full workflow programs ==========

    #[test]
    fn workflow_with_seq() {
        let prog = parse_program(
            r#"
            workflow greet(name: String) -> String {
                let greeting = tool "Generate greeting for {name}" ;
                user "Here is your greeting: {greeting}"
            }
        "#,
        )
        .unwrap();
        if let Declaration::Workflow(w) = &prog.declarations[0] {
            assert!(matches!(w.body, Expr::Seq(_)));
        } else {
            panic!("expected workflow");
        }
    }

    #[test]
    fn workflow_with_while() {
        let prog = parse_program(
            r#"
            workflow schema_builder() -> Schema {
                while (feedback != "yes") {
                    let request = user "What schema?" ;
                    let schema = tool "Create schema: {request}" ;
                    let feedback = user "Ok? {schema}"
                }
            }
        "#,
        )
        .unwrap();
        if let Declaration::Workflow(w) = &prog.declarations[0] {
            assert!(matches!(w.body, Expr::While { .. }));
        } else {
            panic!("expected workflow");
        }
    }

    // ========== Error cases ==========

    #[test]
    fn error_missing_workflow_body() {
        assert!(parse_program("workflow f() -> String").is_err());
    }

    #[test]
    fn error_unclosed_brace() {
        assert!(parse_program(r#"workflow f() -> String { user "hi""#).is_err());
    }

    #[test]
    fn if_without_else() {
        let expr = parse_expr_test(r#"if (x == "a") { tool "b" }"#).unwrap();
        if let Expr::If { else_body, .. } = expr {
            assert!(else_body.is_none());
        } else {
            panic!("expected if");
        }
    }

    // ========== Mutable variables ==========

    #[test]
    fn var_simple() {
        let expr = parse_expr_test(r#"var x = user "name""#).unwrap();
        if let Expr::Let { name, ty, mutable, .. } = expr {
            assert_eq!(name.name, "x");
            assert!(ty.is_none());
            assert!(mutable);
        } else {
            panic!("expected var");
        }
    }

    #[test]
    fn var_typed() {
        let expr = parse_expr_test(r#"var x: Bool = true"#).unwrap();
        if let Expr::Let { name, ty, mutable, .. } = expr {
            assert_eq!(name.name, "x");
            assert!(matches!(ty, Some(Type::Bool)));
            assert!(mutable);
        } else {
            panic!("expected var");
        }
    }

    #[test]
    fn let_is_immutable() {
        let expr = parse_expr_test(r#"let x = user "name""#).unwrap();
        if let Expr::Let { mutable, .. } = expr {
            assert!(!mutable);
        } else {
            panic!("expected let");
        }
    }

    #[test]
    fn assign_simple() {
        let expr = parse_expr_test(r#"x = user "new value""#).unwrap();
        if let Expr::Assign { target, .. } = expr {
            assert_eq!(target.name, "x");
        } else {
            panic!("expected assign");
        }
    }

    #[test]
    fn assign_in_seq() {
        let expr = parse_expr_test(r#"var x = user "a" ; x = tool "b""#).unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 2);
            assert!(matches!(exprs[0], Expr::Let { mutable: true, .. }));
            assert!(matches!(exprs[1], Expr::Assign { .. }));
        } else {
            panic!("expected seq");
        }
    }

    // ========== Full workflow with var/assign ==========

    #[test]
    fn workflow_var_assign_while() {
        let prog = parse_program(
            r#"
            workflow demo() -> Schema {
                var request = user "What schema?" ;
                var done: Bool = false ;
                while (done) {
                    let schema: Schema = tool "Create schema: {request}" ;
                    request = user "Feedback? {schema}" ;
                    done = tool "convert {request} to Bool" ;
                    if (done) {
                        user "Retrying..."
                    }
                }
            }
        "#,
        )
        .unwrap();
        if let Declaration::Workflow(w) = &prog.declarations[0] {
            assert!(matches!(w.body, Expr::Seq(_)));
        } else {
            panic!("expected workflow");
        }
    }

    #[test]
    fn error_assign_non_var() {
        // Can't assign to a literal
        let result = parse_expr_test(r#"42 = "nope""#);
        assert!(result.is_err());
    }

    // ========== Newline as implicit separator ==========

    #[test]
    fn newline_two_exprs() {
        let expr = parse_expr_test("let x = user \"a\"\ntool \"b\"").unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 2);
            assert!(matches!(exprs[0], Expr::Let { .. }));
            assert!(matches!(exprs[1], Expr::Tool { .. }));
        } else {
            panic!("expected seq from newline separation");
        }
    }

    #[test]
    fn newline_three_exprs() {
        let expr =
            parse_expr_test("let a = user \"1\"\nlet b = tool \"2\"\nagent \"3\"").unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 3);
        } else {
            panic!("expected seq");
        }
    }

    #[test]
    fn newline_mixed_with_semicolons() {
        // semicolons and newlines can be mixed
        let expr =
            parse_expr_test("let a = user \"1\" ; let b = tool \"2\"\nagent \"3\"").unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 3);
        } else {
            panic!("expected seq");
        }
    }

    #[test]
    fn newline_in_workflow() {
        let prog = parse_program(
            r#"
            workflow greet(name: String) -> String {
                let greeting = tool "Generate greeting for {name}"
                user "Here is your greeting: {greeting}"
            }
        "#,
        )
        .unwrap();
        if let Declaration::Workflow(w) = &prog.declarations[0] {
            assert!(matches!(w.body, Expr::Seq(_)));
        } else {
            panic!("expected workflow");
        }
    }

    #[test]
    fn newline_var_and_assign() {
        let expr = parse_expr_test("var x = user \"a\"\nx = tool \"b\"").unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 2);
            assert!(matches!(exprs[0], Expr::Let { mutable: true, .. }));
            assert!(matches!(exprs[1], Expr::Assign { .. }));
        } else {
            panic!("expected seq");
        }
    }

    #[test]
    fn newline_after_while() {
        let expr = parse_expr_test(
            "while (x != true) {\n    user \"hi\"\n}\ntool \"next\"",
        )
        .unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 2);
            assert!(matches!(exprs[0], Expr::While { .. }));
            assert!(matches!(exprs[1], Expr::Tool { .. }));
        } else {
            panic!("expected seq");
        }
    }

    #[test]
    fn newline_after_if() {
        let expr = parse_expr_test(
            "if (x == true) {\n    user \"hi\"\n}\ntool \"next\"",
        )
        .unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 2);
            assert!(matches!(exprs[0], Expr::If { .. }));
            assert!(matches!(exprs[1], Expr::Tool { .. }));
        } else {
            panic!("expected seq");
        }
    }

    #[test]
    fn newline_void_user_then_let() {
        let expr =
            parse_expr_test("user \"Working on task\"\nlet x = tool \"do it\"").unwrap();
        if let Expr::Seq(exprs) = expr {
            assert_eq!(exprs.len(), 2);
            assert!(matches!(exprs[0], Expr::User(_)));
            assert!(matches!(exprs[1], Expr::Let { .. }));
        } else {
            panic!("expected seq");
        }
    }

    #[test]
    fn newline_full_workflow_no_semicolons() {
        let prog = parse_program(
            r#"
            type Result = { name: String, score: Size }

            workflow demo() -> Result {
                let name = user "What is your name?"
                let score = tool "Calculate score for {name}"
                { name = name, score = score }
            }
        "#,
        )
        .unwrap();
        assert_eq!(prog.declarations.len(), 2);
        if let Declaration::Workflow(w) = &prog.declarations[1] {
            if let Expr::Seq(exprs) = &w.body {
                assert_eq!(exprs.len(), 3);
            } else {
                panic!("expected seq");
            }
        } else {
            panic!("expected workflow");
        }
    }
}
