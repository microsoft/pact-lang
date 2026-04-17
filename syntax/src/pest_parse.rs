//! Pest-based parser: converts pest `Pairs` into HADL AST types.

use pest::Parser;
use pest_derive::Parser;

use crate::ast::*;

#[derive(Parser)]
#[grammar = "hadl.pest"]
struct HadlParser;

/// Parse a HADL source string into a `Program`.
pub fn parse_program(source: &str) -> Result<Program, String> {
    let pairs = HadlParser::parse(Rule::program, source)
        .map_err(|e| format!("{e}"))?;

    let mut pragmas = Vec::new();
    let mut declarations = Vec::new();

    // The top-level parse returns a single `program` pair containing all children
    for pair in pairs {
        if pair.as_rule() == Rule::program {
            for inner in pair.into_inner() {
                match inner.as_rule() {
                    Rule::pragma => pragmas.push(build_pragma(inner)?),
                    Rule::declaration => declarations.push(build_declaration(inner)?),
                    Rule::EOI => {}
                    _ => {}
                }
            }
        }
    }

    Ok(Program { pragmas, declarations })
}

/// Parse a standalone HADL expression (for string interpolation).
pub fn parse_expr(source: &str) -> Result<Expr, String> {
    let pairs = HadlParser::parse(Rule::expr_entry, source)
        .map_err(|e| format!("{e}"))?;

    for pair in pairs {
        if pair.as_rule() == Rule::expr_entry {
            for inner in pair.into_inner() {
                if inner.as_rule() == Rule::expr {
                    return build_expr(inner);
                }
            }
        }
    }
    Err("No expression found".to_string())
}

// ---------------------------------------------------------------------------
// Pragmas
// ---------------------------------------------------------------------------

fn build_pragma(pair: pest::iterators::Pair<Rule>) -> Result<Pragma, String> {
    let inner = first_inner(pair)?;
    match inner.as_rule() {
        Rule::pragma_kind => {
            let kind = first_inner(inner)?;
            match kind.as_rule() {
                Rule::pragma_policy => {
                    let s = first_inner(kind)?;
                    Ok(Pragma::Policy(build_string(s)?))
                }
                Rule::pragma_retries => {
                    let n = first_inner(kind)?;
                    let raw = n.as_str();
                    let f = raw.parse::<f64>()
                        .map_err(|e| format!("Invalid retries value: {e}"))?;
                    if !f.is_finite() || f < 0.0 || f.fract() != 0.0 || f > u64::MAX as f64 {
                        return Err(format!(
                            "@retries expects a non-negative integer, got `{raw}`"
                        ));
                    }
                    Ok(Pragma::Retries(f as u64))
                }
                _ => Err(format!("Unknown pragma kind: {:?}", kind.as_rule())),
            }
        }
        _ => Err(format!("Unexpected pragma inner: {:?}", inner.as_rule())),
    }
}

// ---------------------------------------------------------------------------
// Declarations
// ---------------------------------------------------------------------------

fn build_declaration(pair: pest::iterators::Pair<Rule>) -> Result<Declaration, String> {
    let inner = first_inner(pair)?;
    match inner.as_rule() {
        Rule::workflow_decl => Ok(Declaration::Workflow(build_workflow(inner)?)),
        Rule::type_decl => Ok(Declaration::Type(build_type_decl(inner)?)),
        _ => Err(format!("Unexpected declaration: {:?}", inner.as_rule())),
    }
}

fn build_workflow(pair: pest::iterators::Pair<Rule>) -> Result<WorkflowDecl, String> {
    let mut inner = pair.into_inner();
    let name = build_ident(next_pair(&mut inner, "workflow name")?)?;

    // Params (optional) and return type
    let mut params = Vec::new();
    let next = next_pair(&mut inner, "params or return type")?;
    let ret_type_pair = if next.as_rule() == Rule::params {
        for param_pair in next.into_inner() {
            params.push(build_param(param_pair)?);
        }
        next_pair(&mut inner, "return type")?
    } else {
        next
    };
    let ret_type = build_type(ret_type_pair)?;

    let body_pair = next_pair(&mut inner, "workflow body")?;
    let body = build_expr_seq(body_pair)?;

    Ok(WorkflowDecl { name, params, ret_type, body })
}

fn build_type_decl(pair: pest::iterators::Pair<Rule>) -> Result<TypeDecl, String> {
    let mut inner = pair.into_inner();
    let name = build_ident(next_pair(&mut inner, "type name")?)?;
    let ty = build_type(next_pair(&mut inner, "type body")?)?;
    Ok(TypeDecl { name, ty })
}

fn build_param(pair: pest::iterators::Pair<Rule>) -> Result<Param, String> {
    let mut inner = pair.into_inner();
    let name = build_ident(next_pair(&mut inner, "param name")?)?;
    let ty = build_type(next_pair(&mut inner, "param type")?)?;
    Ok(Param { name, ty })
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

fn build_type(pair: pest::iterators::Pair<Rule>) -> Result<Type, String> {
    let inner = first_inner(pair)?;
    match inner.as_rule() {
        Rule::ty_arrow => {
            let mut parts = inner.into_inner();
            let arg = build_type(next_pair(&mut parts, "arrow arg")?)?;
            let ret = build_type(next_pair(&mut parts, "arrow ret")?)?;
            Ok(Type::Arrow(Box::new(arg), Box::new(ret)))
        }
        Rule::ty_atom => build_type_atom(first_inner(inner)?),
        // ty can directly contain an atom
        Rule::ty_unit => Ok(Type::Unit),
        Rule::ty_string => Ok(Type::String),
        Rule::ty_number => Ok(Type::Number),
        Rule::ty_bool => Ok(Type::Bool),
        Rule::ty_schema => Ok(Type::Schema),
        Rule::ty_policy => Ok(Type::Policy),
        Rule::ty_named => {
            let ident = build_ident(first_inner(inner)?)?;
            Ok(Type::Named(ident))
        }
        _ => Err(format!("Unexpected type: {:?}", inner.as_rule())),
    }
}

fn build_type_atom(pair: pest::iterators::Pair<Rule>) -> Result<Type, String> {
    match pair.as_rule() {
        Rule::ty_unit => Ok(Type::Unit),
        Rule::ty_string => Ok(Type::String),
        Rule::ty_number => Ok(Type::Number),
        Rule::ty_bool => Ok(Type::Bool),
        Rule::ty_schema => Ok(Type::Schema),
        Rule::ty_policy => Ok(Type::Policy),
        Rule::ty_named => {
            let ident = build_ident(first_inner(pair)?)?;
            Ok(Type::Named(ident))
        }
        _ => Err(format!("Unexpected type atom: {:?}", pair.as_rule())),
    }
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

fn build_expr_seq(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let exprs: Result<Vec<_>, _> = pair.into_inner()
        .filter(|p| p.as_rule() == Rule::expr)
        .map(build_expr)
        .collect();
    let mut exprs = exprs?;
    if exprs.len() == 1 {
        Ok(exprs.pop().unwrap())
    } else {
        Ok(Expr::Seq(exprs))
    }
}

fn build_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner().peekable();
    let left = build_expr_atom(next_pair_from(&mut inner, "expr atom")?)?;

    // Check for comparison operator
    if let Some(op_pair) = inner.next() {
        if op_pair.as_rule() == Rule::cmp_op {
            let right = build_expr_atom(next_pair_from(&mut inner, "comparison rhs")?)?;
            let op = op_pair.as_str();
            let left = Box::new(left);
            let right = Box::new(right);
            return match op {
                "==" => Ok(Expr::Eq(left, right)),
                "!=" => Ok(Expr::NotEq(left, right)),
                "<" => Ok(Expr::Lt(left, right)),
                "<=" => Ok(Expr::Le(left, right)),
                ">" => Ok(Expr::Gt(left, right)),
                ">=" => Ok(Expr::Ge(left, right)),
                _ => Err(format!("Unknown operator: {op}")),
            };
        }
    }

    Ok(left)
}

fn build_expr_atom(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let inner = first_inner(pair)?;
    match inner.as_rule() {
        Rule::let_expr => build_let_expr(inner, false),
        Rule::var_expr => build_let_expr(inner, true),
        Rule::for_expr => build_for_expr(inner),
        Rule::while_expr => build_while_expr(inner),
        Rule::if_expr => build_if_expr(inner),
        Rule::enforce_expr => build_enforce_expr(inner),
        Rule::eval_expr => build_eval_expr(inner),
        Rule::js_expr => build_js_expr(inner),
        Rule::ask_expr => build_ask_expr(inner),
        Rule::say_expr => build_say_expr(inner),
        Rule::tool_expr => build_tool_expr(inner),
        Rule::agent_expr => build_agent_expr(inner),
        Rule::paren_expr => build_expr(first_inner(inner)?),
        Rule::string_lit => {
            let s = build_string(inner)?;
            Ok(Expr::StringLit(s))
        }
        Rule::number_lit => {
            let span = span_of(&inner);
            let value = inner.as_str().parse::<f64>()
                .map_err(|e| format!("Invalid number literal: {e}"))?;
            Ok(Expr::NumberLit { value, span })
        }
        Rule::bool_lit => {
            let span = span_of(&inner);
            let value = inner.as_str() == "true";
            Ok(Expr::BoolLit { value, span })
        }
        Rule::assign_or_var => build_assign_or_var(inner),
        _ => Err(format!("Unexpected expression: {:?}", inner.as_rule())),
    }
}

// --- Individual expression builders ---

fn build_let_expr(pair: pest::iterators::Pair<Rule>, mutable: bool) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let name = build_ident(next_pair(&mut inner, "let name")?)?;

    // Optional type annotation, then value
    let next = next_pair(&mut inner, "let type or value")?;
    let (ty, value_pair) = if next.as_rule() == Rule::ty {
        (Some(build_type(next)?), next_pair(&mut inner, "let value")?)
    } else {
        (None, next)
    };
    let value = build_expr(value_pair)?;

    Ok(Expr::Let { name, ty, value: Box::new(value), mutable })
}

fn build_for_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let item = build_ident(next_pair(&mut inner, "for item")?)?;
    let collection = build_expr(next_pair(&mut inner, "for collection")?)?;
    let body = build_expr_seq(next_pair(&mut inner, "for body")?)?;
    Ok(Expr::For { item, collection: Box::new(collection), body: Box::new(body) })
}

fn build_while_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let cond = build_expr(next_pair(&mut inner, "while condition")?)?;
    let body = build_expr_seq(next_pair(&mut inner, "while body")?)?;
    Ok(Expr::While { cond: Box::new(cond), body: Box::new(body) })
}

fn build_if_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let cond = build_expr(next_pair(&mut inner, "if condition")?)?;
    let then_body = build_expr_seq(next_pair(&mut inner, "if then body")?)?;

    let else_body = if let Some(else_pair) = inner.next() {
        if else_pair.as_rule() == Rule::else_branch {
            Some(Box::new(build_expr_seq(first_inner(else_pair)?)?))
        } else {
            None
        }
    } else {
        None
    };

    Ok(Expr::If { cond: Box::new(cond), then_body: Box::new(then_body), else_body })
}

fn build_enforce_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let inner = first_inner(pair)?;
    let policy = build_ident(inner)?;
    Ok(Expr::Enforce { policy })
}

fn build_eval_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let func = build_expr_atom(next_pair(&mut inner, "eval function")?)?;
    let mut args = Vec::new();
    if let Some(args_pair) = inner.next() {
        if args_pair.as_rule() == Rule::eval_args {
            for arg in args_pair.into_inner() {
                args.push(build_expr(arg)?);
            }
        }
    }
    Ok(Expr::Eval { func: Box::new(func), args })
}

fn build_js_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let inner = first_inner(pair)?;
    let span = span_of(&inner);
    let code = match inner.as_rule() {
        Rule::js_block => {
            // Strip outer braces, trim whitespace
            let raw = inner.as_str();
            raw[1..raw.len() - 1].trim().to_string()
        }
        Rule::js_inline => inner.as_str().trim().to_string(),
        _ => return Err(format!("Unexpected js rule: {:?}", inner.as_rule())),
    };
    Ok(Expr::Js(JsExpr { code, span }))
}

fn build_ask_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let str_pair = first_inner(pair)?;
    let prompt = Prompt::Lit(build_string(str_pair)?);
    Ok(Expr::Ask(prompt))
}

fn build_say_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let str_pair = first_inner(pair)?;
    let prompt = Prompt::Lit(build_string(str_pair)?);
    Ok(Expr::Say(prompt))
}

fn build_tool_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let str_pair = next_pair(&mut inner, "tool prompt")?;
    let prompt = Prompt::Lit(build_string(str_pair)?);
    let principal = if let Some(as_pair) = inner.next() {
        Some(build_principal_ref(as_pair)?)
    } else {
        None
    };
    Ok(Expr::Tool { prompt, principal })
}

fn build_agent_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let str_pair = next_pair(&mut inner, "agent prompt")?;
    let prompt = Prompt::Lit(build_string(str_pair)?);
    let principal = if let Some(as_pair) = inner.next() {
        Some(build_principal_ref(as_pair)?)
    } else {
        None
    };
    Ok(Expr::Agent { prompt, principal })
}

fn build_principal_ref(as_pair: pest::iterators::Pair<Rule>) -> Result<PrincipalRef, String> {
    let inner = first_inner(as_pair)?;
    match inner.as_rule() {
        Rule::string_lit => Ok(PrincipalRef::Lit(build_string(inner)?)),
        Rule::ident => Ok(PrincipalRef::Var(build_ident(inner)?)),
        _ => Err(format!("Expected string or identifier in as clause, got {:?}", inner.as_rule())),
    }
}

fn build_assign_or_var(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner().peekable();
    let ident_pair = next_pair_from(&mut inner, "ident")?;
    let ident = build_ident(ident_pair)?;

    if let Some(value_pair) = inner.next() {
        // Assignment: ident = expr
        let value = build_expr(value_pair)?;
        Ok(Expr::Assign { target: ident, value: Box::new(value) })
    } else {
        // Variable reference
        Ok(Expr::Var(ident))
    }
}

// ---------------------------------------------------------------------------
// Terminals
// ---------------------------------------------------------------------------

fn build_ident(pair: pest::iterators::Pair<Rule>) -> Result<Ident, String> {
    Ok(Ident {
        name: pair.as_str().to_string(),
        span: span_of(&pair),
    })
}

fn build_string(pair: pest::iterators::Pair<Rule>) -> Result<LitStr, String> {
    let span = span_of(&pair);
    let raw = pair.as_str();
    // Strip surrounding quotes
    let value = if raw.starts_with('"') && raw.ends_with('"') {
        raw[1..raw.len() - 1].to_string()
    } else {
        raw.to_string()
    };
    // Process escape sequences
    let value = value
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\\", "\\")
        .replace("\\\"", "\"");

    // Parse interpolation parts: `js_expr`
    let parts = parse_string_parts(&value)?;

    Ok(LitStr { value, span, parts })
}

/// Parse a string into interpolation parts.
/// `` `code` `` → JsExpr, everything else → Literal.
fn parse_string_parts(s: &str) -> Result<Vec<StringPart>, String> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut chars = s.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '`' => {
                // Flush literal
                if !literal.is_empty() {
                    parts.push(StringPart::Literal(std::mem::take(&mut literal)));
                }
                // Collect until matching '`'
                let mut js_str = String::new();
                for c in chars.by_ref() {
                    if c == '`' { break; }
                    js_str.push(c);
                }
                parts.push(StringPart::JsExpr(js_str));
            }
            _ => literal.push(ch),
        }
    }

    // Flush remaining literal
    if !literal.is_empty() {
        parts.push(StringPart::Literal(literal));
    }

    Ok(parts)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn span_of(pair: &pest::iterators::Pair<Rule>) -> Span {
    let pest_span = pair.as_span();
    Span::new(pest_span.start(), pest_span.end())
}

fn first_inner(pair: pest::iterators::Pair<Rule>) -> Result<pest::iterators::Pair<Rule>, String> {
    pair.into_inner()
        .next()
        .ok_or_else(|| "Expected inner pair but found none".to_string())
}

fn next_pair<'a>(
    inner: &mut pest::iterators::Pairs<'a, Rule>,
    context: &str,
) -> Result<pest::iterators::Pair<'a, Rule>, String> {
    inner.next().ok_or_else(|| format!("Expected {context}"))
}

fn next_pair_from<'a>(
    inner: &mut std::iter::Peekable<pest::iterators::Pairs<'a, Rule>>,
    context: &str,
) -> Result<pest::iterators::Pair<'a, Rule>, String> {
    inner.next().ok_or_else(|| format!("Expected {context}"))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hello_world() {
        let src = r#"
workflow hello() -> String {
    let name = ask "What is your name?"
    ask "Hello {name}!"
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
        match &program.declarations[0] {
            Declaration::Workflow(wf) => {
                assert_eq!(wf.name.name, "hello");
                assert!(wf.params.is_empty());
            }
            _ => panic!("Expected workflow"),
        }
    }

    #[test]
    fn parse_type_decl() {
        let src = r#"
type Person = Schema

workflow greet(p: Person) -> String {
    ask "Hello"
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 2);
        match &program.declarations[0] {
            Declaration::Type(td) => assert_eq!(td.name.name, "Person"),
            _ => panic!("Expected type decl"),
        }
    }

    #[test]
    fn parse_pragma() {
        let src = r#"
@policy "policies.json"

workflow demo() -> String {
    ask "hi"
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.pragmas.len(), 1);
        match &program.pragmas[0] {
            Pragma::Policy(lit) => assert_eq!(lit.value, "policies.json"),
            _ => panic!("Expected Policy pragma"),
        }
    }

    #[test]
    fn parse_js_expr() {
        let src = r#"
workflow calc() -> Number {
    let x = js 2 + 3
    x
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
    }

    #[test]
    fn parse_js_block() {
        let src = r#"
workflow f() -> Number {
    let x: Number = js {
        var a = 10
        var b = 20
        a + b
    }
    x
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
        // Verify the JS code was extracted correctly
        if let Declaration::Workflow(wf) = &program.declarations[0] {
            let exprs = match &wf.body {
                Expr::Seq(v) => v,
                other => panic!("Expected Seq, got {:?}", other),
            };
            if let Expr::Let { value, .. } = &exprs[0] {
                if let Expr::Js(js) = value.as_ref() {
                    assert!(js.code.contains("var a = 10"));
                    assert!(js.code.contains("var b = 20"));
                    assert!(js.code.contains("a + b"));
                } else {
                    panic!("Expected Expr::Js");
                }
            } else {
                panic!("Expected Expr::Let");
            }
        } else {
            panic!("Expected Declaration::Workflow");
        }
    }

    #[test]
    fn parse_js_block_nested_braces() {
        let src = r#"
workflow f() -> String {
    let x: String = js {
        function greet(name) {
            return "Hello, " + name
        }
        greet("world")
    }
    x
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
        // Verify nested braces are preserved in the JS code
        if let Declaration::Workflow(wf) = &program.declarations[0] {
            let exprs = match &wf.body {
                Expr::Seq(v) => v,
                other => panic!("Expected Seq, got {:?}", other),
            };
            if let Expr::Let { value, .. } = &exprs[0] {
                if let Expr::Js(js) = value.as_ref() {
                    assert!(
                        js.code.contains("function greet(name) {"),
                        "Nested opening brace missing"
                    );
                    assert!(js.code.contains("greet(\"world\")"));
                } else {
                    panic!("Expected Expr::Js");
                }
            } else {
                panic!("Expected Expr::Let");
            }
        } else {
            panic!("Expected Declaration::Workflow");
        }
    }

    #[test]
    fn parse_js_block_deeply_nested() {
        let src = r#"
workflow f() -> Number {
    let x: Number = js {
        function outer() {
            function inner() {
                return 42
            }
            return inner()
        }
        outer()
    }
    x
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
        if let Declaration::Workflow(wf) = &program.declarations[0] {
            let exprs = match &wf.body {
                Expr::Seq(v) => v,
                other => panic!("Expected Seq, got {:?}", other),
            };
            if let Expr::Let { value, .. } = &exprs[0] {
                if let Expr::Js(js) = value.as_ref() {
                    assert!(js.code.contains("function inner()"));
                    assert!(js.code.contains("return 42"));
                    assert!(js.code.contains("outer()"));
                } else {
                    panic!("Expected Expr::Js");
                }
            } else {
                panic!("Expected Expr::Let");
            }
        } else {
            panic!("Expected Declaration::Workflow");
        }
    }

    #[test]
    fn parse_tool_with_principal() {
        let src = r#"
workflow demo() -> String {
    let result: String = tool "Query data" as "admin"
    result
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
    }

    #[test]
    fn parse_control_flow() {
        let src = r#"
workflow demo() -> String {
    var x: Bool = true
    while (x == true) {
        x = tool "check"
    }
    if (x == false) {
        ask "done"
    } else {
        ask "not done"
    }
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
    }

    #[test]
    fn parse_for_loop() {
        let src = r#"
workflow demo() -> String {
    let items = js [1, 2, 3]
    for item in items {
        ask "Item: `item`"
    }
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
    }

    // ===================================================================
    // Literals
    // ===================================================================

    #[test]
    fn parse_string_escapes() {
        let src = r#"
workflow esc() -> String {
    ask "line1\nline2\\end\"done"
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::Ask(Prompt::Lit(lit)) => {
                assert!(lit.value.contains('\n'), "should contain literal newline");
                assert!(lit.value.contains('\\'), "should contain literal backslash");
                assert!(lit.value.contains('"'), "should contain literal quote");
                assert_eq!(lit.value, "line1\nline2\\end\"done");
            }
            other => panic!("Expected Ask prompt, got: {other:?}"),
        }
    }

    #[test]
    fn parse_number_literals() {
        let src = r#"
workflow numbers() -> Number {
    let a = 0
    let b = 42
    let c = 999999
    c
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 4);
                let expected = [0.0_f64, 42.0, 999999.0];
                for (i, exp) in expected.iter().enumerate() {
                    match &exprs[i] {
                        Expr::Let { value, .. } => match value.as_ref() {
                            Expr::NumberLit { value: v, .. } => assert_eq!(v, exp),
                            other => panic!("Expected NumberLit, got: {other:?}"),
                        },
                        other => panic!("Expected Let, got: {other:?}"),
                    }
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    // ===================================================================
    // Number literal edge cases
    // ===================================================================

    #[test]
    fn parse_negative_number_lit() {
        let src = "workflow f() -> Number { -42 }";
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::NumberLit { value, .. } => assert_eq!(*value, -42.0),
            other => panic!("Expected NumberLit(-42), got: {other:?}"),
        }
    }

    #[test]
    fn parse_fractional_number_lit() {
        let src = "workflow f() -> Number { 3.14 }";
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::NumberLit { value, .. } => assert!((*value - 3.14).abs() < 1e-9),
            other => panic!("Expected NumberLit(3.14), got: {other:?}"),
        }
    }

    #[test]
    fn parse_exponent_number_lit() {
        for lit in &["1e3", "2.5e10", "1.5E-2", "-.5e+2"] {
            let src = format!("workflow f() -> Number {{ {lit} }}");
            let program = parse_program(&src)
                .unwrap_or_else(|e| panic!("Failed to parse {lit}: {e}"));
            let wf = match &program.declarations[0] {
                Declaration::Workflow(wf) => wf,
                _ => panic!("Expected workflow"),
            };
            match &wf.body {
                Expr::NumberLit { .. } => {}
                other => panic!("Expected NumberLit for {lit}, got: {other:?}"),
            }
        }
    }

    #[test]
    fn parse_leading_dot_number_lit() {
        let src = "workflow f() -> Number { .25 }";
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::NumberLit { value, .. } => assert_eq!(*value, 0.25),
            other => panic!("Expected NumberLit(0.25), got: {other:?}"),
        }
    }

    #[test]
    fn retries_rejects_fractional() {
        let src = "@retries 3.5\nworkflow f() -> Number { 1 }";
        let err = parse_program(src).unwrap_err();
        assert!(
            err.contains("@retries"),
            "expected @retries error; got: {err}"
        );
    }

    #[test]
    fn retries_rejects_negative() {
        let src = "@retries -1\nworkflow f() -> Number { 1 }";
        let err = parse_program(src).unwrap_err();
        assert!(
            err.contains("@retries") || err.contains("expected"),
            "expected parse error; got: {err}"
        );
    }

    #[test]
    fn retries_accepts_nonnegative_integer() {
        let src = "@retries 5\nworkflow f() -> Number { 1 }";
        let program = parse_program(src).unwrap();
        assert!(program
            .pragmas
            .iter()
            .any(|p| matches!(p, Pragma::Retries(5))));
    }

    // ===================================================================
    // Operators
    // ===================================================================

    #[test]
    fn parse_all_comparisons() {
        let ops = [
            ("==", "Eq"),
            ("!=", "NotEq"),
            ("<", "Lt"),
            ("<=", "Le"),
            (">", "Gt"),
            (">=", "Ge"),
        ];
        for (op_str, op_name) in &ops {
            let src = format!(
                "workflow cmp() -> Bool {{\n    1 {} 2\n}}\n",
                op_str
            );
            let program = parse_program(&src)
                .unwrap_or_else(|e| panic!("Failed to parse '{op_str}': {e}"));
            let wf = match &program.declarations[0] {
                Declaration::Workflow(wf) => wf,
                _ => panic!("Expected workflow for op '{op_str}'"),
            };
            let variant = match &wf.body {
                Expr::Eq(..) => "Eq",
                Expr::NotEq(..) => "NotEq",
                Expr::Lt(..) => "Lt",
                Expr::Le(..) => "Le",
                Expr::Gt(..) => "Gt",
                Expr::Ge(..) => "Ge",
                other => panic!("Expected comparison for '{op_str}', got: {other:?}"),
            };
            assert_eq!(variant, *op_name, "Op '{op_str}' => {variant} != {op_name}");
        }
    }

    // ===================================================================
    // Control flow
    // ===================================================================

    #[test]
    fn parse_if_without_else() {
        let src = r#"
workflow noelse() -> String {
    if (true) {
        ask "yes"
    }
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::If { cond, else_body, .. } => {
                match cond.as_ref() {
                    Expr::BoolLit { value: true, .. } => {}
                    other => panic!("Expected BoolLit(true), got: {other:?}"),
                }
                assert!(else_body.is_none(), "else_body should be None");
            }
            other => panic!("Expected If, got: {other:?}"),
        }
    }

    #[test]
    fn parse_nested_if() {
        let src = r#"
workflow nested_if() -> String {
    if (true) {
        if (false) {
            ask "inner"
        } else {
            ask "inner else"
        }
    } else {
        ask "outer else"
    }
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::If { cond, then_body, else_body } => {
                match cond.as_ref() {
                    Expr::BoolLit { value: true, .. } => {}
                    other => panic!("Expected true, got: {other:?}"),
                }
                match then_body.as_ref() {
                    Expr::If { cond: ic, else_body: ie, .. } => {
                        match ic.as_ref() {
                            Expr::BoolLit { value: false, .. } => {}
                            other => panic!("Expected false, got: {other:?}"),
                        }
                        assert!(ie.is_some(), "inner else should exist");
                    }
                    other => panic!("Expected inner If, got: {other:?}"),
                }
                assert!(else_body.is_some(), "outer else should exist");
            }
            other => panic!("Expected If, got: {other:?}"),
        }
    }

    #[test]
    fn parse_while_with_comparison() {
        let src = r#"
workflow wloop() -> String {
    var x = "start"
    while (x != "done") {
        x = tool "check status"
    }
    x
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        let wh = match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 3);
                &exprs[1]
            }
            other => panic!("Expected Seq, got: {other:?}"),
        };
        match wh {
            Expr::While { cond, .. } => match cond.as_ref() {
                Expr::NotEq(lhs, rhs) => {
                    match lhs.as_ref() {
                        Expr::Var(v) => assert_eq!(v.name, "x"),
                        other => panic!("Expected Var, got: {other:?}"),
                    }
                    match rhs.as_ref() {
                        Expr::StringLit(s) => assert_eq!(s.value, "done"),
                        other => panic!("Expected StringLit, got: {other:?}"),
                    }
                }
                other => panic!("Expected NotEq, got: {other:?}"),
            },
            other => panic!("Expected While, got: {other:?}"),
        }
    }

    #[test]
    fn parse_semicolons() {
        let src = r#"
workflow semi() -> Number {
    let a = 1; let b = 2; a
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 3);
                match &exprs[0] {
                    Expr::Let { name, mutable: false, .. } => assert_eq!(name.name, "a"),
                    other => panic!("Expected let a, got: {other:?}"),
                }
                match &exprs[1] {
                    Expr::Let { name, mutable: false, .. } => assert_eq!(name.name, "b"),
                    other => panic!("Expected let b, got: {other:?}"),
                }
                match &exprs[2] {
                    Expr::Var(v) => assert_eq!(v.name, "a"),
                    other => panic!("Expected Var(a), got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    // ===================================================================
    // Comments
    // ===================================================================

    #[test]
    fn parse_with_comments() {
        let src = r#"
// This is a top-level comment
workflow commented() -> String {
    // This is a body comment
    ask "hello"
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        assert_eq!(wf.name.name, "commented");
        match &wf.body {
            Expr::Ask(Prompt::Lit(s)) => assert_eq!(s.value, "hello"),
            other => panic!("Expected Ask, got: {other:?}"),
        }
    }

    #[test]
    fn parse_inline_comment() {
        let src = r#"
workflow inlined() -> Number {
    let x = 42 // inline comment after let
    x // return x
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 2);
                match &exprs[0] {
                    Expr::Let { name, value, .. } => {
                        assert_eq!(name.name, "x");
                        match value.as_ref() {
                            Expr::NumberLit { value: v, .. } if *v == 42.0 => {}
                            other => panic!("Expected NumberLit(42), got: {other:?}"),
                        }
                    }
                    other => panic!("Expected Let, got: {other:?}"),
                }
                match &exprs[1] {
                    Expr::Var(v) => assert_eq!(v.name, "x"),
                    other => panic!("Expected Var, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    // ===================================================================
    // Multi-workflow
    // ===================================================================

    #[test]
    fn parse_multiple_workflows() {
        let src = r#"
workflow first() -> String {
    ask "I am first"
}

workflow second() -> Number {
    42
}

workflow third(x: Bool) -> String {
    if (x) { ask "yes" } else { ask "no" }
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 3);
        let names: Vec<&str> = program
            .declarations
            .iter()
            .map(|d| match d {
                Declaration::Workflow(wf) => wf.name.name.as_str(),
                _ => panic!("Expected workflow"),
            })
            .collect();
        assert_eq!(names, vec!["first", "second", "third"]);
    }

    #[test]
    fn parse_type_and_workflow() {
        let src = r#"
type Config = Schema

workflow run(cfg: Config) -> String {
    ask "config mode"
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 2);
        match &program.declarations[0] {
            Declaration::Type(td) => {
                assert_eq!(td.name.name, "Config");
                assert!(matches!(&td.ty, Type::Schema));
            }
            other => panic!("Expected Type declaration, got: {other:?}"),
        }
        match &program.declarations[1] {
            Declaration::Workflow(wf) => {
                assert_eq!(wf.name.name, "run");
                assert_eq!(wf.params.len(), 1);
                assert_eq!(wf.params[0].name.name, "cfg");
            }
            other => panic!("Expected Workflow, got: {other:?}"),
        }
    }

    // ===================================================================
    // Prompts
    // ===================================================================

    #[test]
    fn parse_agent_with_principal() {
        let src = r#"
workflow delegate() -> String {
    agent "do something" as "my_agent"
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::Agent { prompt, principal } => {
                match prompt {
                    Prompt::Lit(s) => assert_eq!(s.value, "do something"),
                }
                let p = principal.as_ref().expect("should have principal");
                match p {
                    PrincipalRef::Lit(lit) => assert_eq!(lit.value, "my_agent"),
                    PrincipalRef::Var(_) => panic!("Expected Lit principal"),
                }
            }
            other => panic!("Expected Agent, got: {other:?}"),
        }
    }

    #[test]
    fn parse_string_interpolation() {
        let src = r#"
workflow greet() -> String {
    let name = "Alice"
    let age = 30
    ask "Hello `name`, you are `age`"
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        let user_expr = match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 3);
                &exprs[2]
            }
            other => panic!("Expected Seq, got: {other:?}"),
        };
        match user_expr {
            Expr::Ask(Prompt::Lit(s)) => {
                assert!(s.value.contains("`name`"));
                assert!(s.value.contains("`age`"));
            }
            other => panic!("Expected Ask prompt, got: {other:?}"),
        }
    }

    // ===================================================================
    // Edge cases
    // ===================================================================

    #[test]
    fn parse_empty_program() {
        let program = parse_program("").unwrap();
        assert!(program.pragmas.is_empty());
        assert!(program.declarations.is_empty());
    }

    #[test]
    fn parse_mutable_var_and_assign() {
        let src = r#"
workflow mutate() -> Number {
    var x = 1
    x = 2
    x
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 3);
                // var x = 1
                match &exprs[0] {
                    Expr::Let { name, mutable, value, .. } => {
                        assert_eq!(name.name, "x");
                        assert!(*mutable, "should be mutable (var)");
                        match value.as_ref() {
                            Expr::NumberLit { value: v, .. } if *v == 1.0 => {}
                            other => panic!("Expected NumberLit(1), got: {other:?}"),
                        }
                    }
                    other => panic!("Expected Let, got: {other:?}"),
                }
                // x = 2
                match &exprs[1] {
                    Expr::Assign { target, value } => {
                        assert_eq!(target.name, "x");
                        match value.as_ref() {
                            Expr::NumberLit { value: v, .. } if *v == 2.0 => {}
                            other => panic!("Expected NumberLit(2), got: {other:?}"),
                        }
                    }
                    other => panic!("Expected Assign, got: {other:?}"),
                }
                // x
                match &exprs[2] {
                    Expr::Var(v) => assert_eq!(v.name, "x"),
                    other => panic!("Expected Var, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    // ===================================================================
    // Error cases (should fail to parse)
    // ===================================================================

    #[test]
    fn parse_error_reserved_word_as_ident() {
        // "if" is reserved and cannot be used as a variable name
        let src = r#"
workflow bad() -> Number {
    let if = 1
    if
}
"#;
        assert!(
            parse_program(src).is_err(),
            "Using reserved word 'if' as identifier should fail"
        );

        // "while" is also reserved
        let src2 = r#"
workflow bad2() -> Number {
    let while = 1
    while
}
"#;
        assert!(
            parse_program(src2).is_err(),
            "Using reserved word 'while' as identifier should fail"
        );

        // "let" is also reserved
        let src3 = r#"
workflow bad3() -> Number {
    let let = 1
    let
}
"#;
        assert!(
            parse_program(src3).is_err(),
            "Using reserved word 'let' as identifier should fail"
        );
    }

    #[test]
    fn parse_enforce_expr() {
        let src = r#"
workflow demo() -> String {
    let rules: Policy = tool "generate policy"
    enforce rules
    "done"
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        // Body is a Seq with [Let, Enforce, StringLit]
        match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 3);
                match &exprs[1] {
                    Expr::Enforce { policy } => {
                        assert_eq!(policy.name, "rules");
                    }
                    other => panic!("Expected Enforce, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    #[test]
    fn parse_enforce_is_reserved() {
        // "enforce" should not be usable as a variable name
        let src = r#"
workflow bad() -> Number {
    let enforce = 1
    enforce
}
"#;
        assert!(
            parse_program(src).is_err(),
            "Using reserved word 'enforce' as identifier should fail"
        );
    }
}
