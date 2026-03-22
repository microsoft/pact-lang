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
                    let value = n.as_str().parse::<u64>()
                        .map_err(|e| format!("Invalid retries value: {e}"))?;
                    Ok(Pragma::Retries(value))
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
        Rule::ty_size => Ok(Type::Size),
        Rule::ty_bool => Ok(Type::Bool),
        Rule::ty_schema => Ok(Type::Schema),
        Rule::ty_array => {
            let inner_ty = build_type(first_inner(inner)?)?;
            Ok(Type::Array(Box::new(inner_ty)))
        }
        Rule::ty_record => {
            let fields: Result<Vec<_>, _> = inner.into_inner()
                .map(build_field)
                .collect();
            Ok(Type::Record(fields?))
        }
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
        Rule::ty_size => Ok(Type::Size),
        Rule::ty_bool => Ok(Type::Bool),
        Rule::ty_schema => Ok(Type::Schema),
        Rule::ty_array => {
            let inner_ty = build_type(first_inner(pair)?)?;
            Ok(Type::Array(Box::new(inner_ty)))
        }
        Rule::ty_record => {
            let fields: Result<Vec<_>, _> = pair.into_inner()
                .map(build_field)
                .collect();
            Ok(Type::Record(fields?))
        }
        Rule::ty_named => {
            let ident = build_ident(first_inner(pair)?)?;
            Ok(Type::Named(ident))
        }
        _ => Err(format!("Unexpected type atom: {:?}", pair.as_rule())),
    }
}

fn build_field(pair: pest::iterators::Pair<Rule>) -> Result<Field, String> {
    let mut inner = pair.into_inner();
    let name = build_ident(next_pair(&mut inner, "field name")?)?;
    let ty = build_type(next_pair(&mut inner, "field type")?)?;
    Ok(Field { name, ty })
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
    let left = build_expr_primary(next_pair_from(&mut inner, "expr primary")?)?;

    // Check for comparison operator
    if let Some(op_pair) = inner.next() {
        if op_pair.as_rule() == Rule::cmp_op {
            let right = build_expr_primary(next_pair_from(&mut inner, "comparison rhs")?)?;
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

fn build_expr_primary(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let atom = next_pair(&mut inner, "expr atom")?;
    let mut expr = build_expr_atom(atom)?;

    // Apply postfix operators
    for postfix in inner {
        match postfix.as_rule() {
            Rule::postfix => {
                let op = first_inner(postfix)?;
                match op.as_rule() {
                    Rule::field_access => {
                        let field = build_ident(first_inner(op)?)?;
                        expr = Expr::FieldAccess { base: Box::new(expr), field };
                    }
                    Rule::index_access => {
                        let index = build_expr(first_inner(op)?)?;
                        expr = Expr::Index { base: Box::new(expr), index: Box::new(index) };
                    }
                    _ => return Err(format!("Unknown postfix: {:?}", op.as_rule())),
                }
            }
            _ => return Err(format!("Expected postfix, got: {:?}", postfix.as_rule())),
        }
    }

    Ok(expr)
}

fn build_expr_atom(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let inner = first_inner(pair)?;
    match inner.as_rule() {
        Rule::let_expr => build_let_expr(inner, false),
        Rule::var_expr => build_let_expr(inner, true),
        Rule::for_expr => build_for_expr(inner),
        Rule::while_expr => build_while_expr(inner),
        Rule::if_expr => build_if_expr(inner),
        Rule::eval_expr => build_eval_expr(inner),
        Rule::js_expr => build_js_expr(inner),
        Rule::user_expr => build_user_expr(inner),
        Rule::tool_expr => build_tool_expr(inner),
        Rule::agent_expr => build_agent_expr(inner),
        Rule::record_update => build_record_update(inner),
        Rule::record_expr => build_record_expr(inner),
        Rule::array_expr => build_array_expr(inner),
        Rule::paren_expr => build_expr(first_inner(inner)?),
        Rule::string_lit => {
            let s = build_string(inner)?;
            Ok(Expr::StringLit(s))
        }
        Rule::size_lit => {
            let span = span_of(&inner);
            let value = inner.as_str().parse::<u64>()
                .map_err(|e| format!("Invalid size literal: {e}"))?;
            Ok(Expr::SizeLit { value, span })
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

fn build_eval_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let func = build_expr_primary(next_pair(&mut inner, "eval function")?)?;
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

fn build_user_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let str_pair = first_inner(pair)?;
    let prompt = Prompt::Lit(build_string(str_pair)?);
    Ok(Expr::User(prompt))
}

fn build_tool_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let str_pair = next_pair(&mut inner, "tool prompt")?;
    let prompt = Prompt::Lit(build_string(str_pair)?);
    let principal = if let Some(as_pair) = inner.next() {
        Some(build_string(first_inner(as_pair)?)?)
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
        Some(build_string(first_inner(as_pair)?)?)
    } else {
        None
    };
    Ok(Expr::Agent { prompt, principal })
}

fn build_record_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let fields: Result<Vec<_>, _> = pair.into_inner()
        .map(build_field_init)
        .collect();
    Ok(Expr::Record(fields?))
}

fn build_record_update(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner();
    let base = build_expr_primary(next_pair(&mut inner, "record update base")?)?;
    let updates: Result<Vec<_>, _> = inner.map(build_field_init).collect();
    Ok(Expr::RecordUpdate { base: Box::new(base), updates: updates? })
}

fn build_array_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let elems: Result<Vec<_>, _> = pair.into_inner()
        .map(build_expr)
        .collect();
    Ok(Expr::Array(elems?))
}

fn build_assign_or_var(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let mut inner = pair.into_inner().peekable();
    let ident_pair = next_pair_from(&mut inner, "ident")?;
    let ident = build_ident(ident_pair)?;

    // Collect any postfix operators (present for field/index assignment)
    let mut postfixes = Vec::new();
    while inner.peek().map(|p| p.as_rule()) == Some(Rule::postfix) {
        postfixes.push(inner.next().unwrap());
    }

    if !postfixes.is_empty() {
        // Field/index assignment: ident ~ postfix+ ~ "=" ~ expr
        let value_pair = next_pair_from(&mut inner, "assignment value")?;
        let value = build_expr(value_pair)?;

        // Build intermediate access chain from all-but-last postfix,
        // then use the last postfix to determine FieldAssign vs IndexAssign.
        let mut base = Expr::Var(ident);
        let last_idx = postfixes.len() - 1;
        for (i, postfix) in postfixes.into_iter().enumerate() {
            let op = first_inner(postfix)?;
            if i < last_idx {
                // Intermediate postfix → read access
                match op.as_rule() {
                    Rule::field_access => {
                        let field = build_ident(first_inner(op)?)?;
                        base = Expr::FieldAccess { base: Box::new(base), field };
                    }
                    Rule::index_access => {
                        let index = build_expr(first_inner(op)?)?;
                        base = Expr::Index { base: Box::new(base), index: Box::new(index) };
                    }
                    _ => return Err(format!("Unknown postfix: {:?}", op.as_rule())),
                }
            } else {
                // Last postfix → assignment
                match op.as_rule() {
                    Rule::field_access => {
                        let field = build_ident(first_inner(op)?)?;
                        return Ok(Expr::FieldAssign {
                            base: Box::new(base),
                            field,
                            value: Box::new(value),
                        });
                    }
                    Rule::index_access => {
                        let index = build_expr(first_inner(op)?)?;
                        return Ok(Expr::IndexAssign {
                            base: Box::new(base),
                            index: Box::new(index),
                            value: Box::new(value),
                        });
                    }
                    _ => return Err(format!("Unknown postfix: {:?}", op.as_rule())),
                }
            }
        }
        unreachable!("postfixes is non-empty")
    } else if let Some(value_pair) = inner.next() {
        // Assignment: ident = expr
        let value = build_expr(value_pair)?;
        Ok(Expr::Assign { target: ident, value: Box::new(value) })
    } else {
        // Variable reference
        Ok(Expr::Var(ident))
    }
}

fn build_field_init(pair: pest::iterators::Pair<Rule>) -> Result<FieldInit, String> {
    let mut inner = pair.into_inner();
    let name = build_ident(next_pair(&mut inner, "field init name")?)?;
    let value = build_expr(next_pair(&mut inner, "field init value")?)?;
    Ok(FieldInit { name, value })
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

    // Parse interpolation parts: {hadl_expr} and `js_expr`
    let parts = parse_string_parts(&value)?;

    Ok(LitStr { value, span, parts })
}

/// Parse a string into interpolation parts.
/// `{expr}` → HadlExpr, `` `code` `` → JsExpr, everything else → Literal.
fn parse_string_parts(s: &str) -> Result<Vec<StringPart>, String> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut chars = s.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                // Flush literal
                if !literal.is_empty() {
                    parts.push(StringPart::Literal(std::mem::take(&mut literal)));
                }
                // Collect until matching '}'
                let mut depth = 1;
                let mut expr_str = String::new();
                for c in chars.by_ref() {
                    if c == '{' { depth += 1; }
                    if c == '}' { depth -= 1; if depth == 0 { break; } }
                    expr_str.push(c);
                }
                if depth != 0 {
                    return Err("Unclosed { in string interpolation".to_string());
                }
                // Parse as HADL expression
                let expr = parse_expr(&expr_str)
                    .map_err(|e| format!("Invalid expression in {{{}}}:  {}", expr_str, e))?;
                parts.push(StringPart::HadlExpr(Box::new(expr)));
            }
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
    let name = user "What is your name?"
    user "Hello {name}!"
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
type Person = { name: String, age: Size }

workflow greet(p: Person) -> String {
    user "Hello"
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
    user "hi"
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
workflow calc() -> Size {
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
workflow f() -> Size {
    let x: Size = js {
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
workflow f() -> Size {
    let x: Size = js {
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
        user "done"
    } else {
        user "not done"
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
    let items = [1, 2, 3]
    for item in items {
        user "Item: {item}"
    }
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
    }

    #[test]
    fn parse_record_and_field_access() {
        let src = r#"
workflow demo() -> String {
    let person = { name = "John", age = 42 }
    user "Name: {person.name}"
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 1);
    }

    // ===================================================================
    // Literals
    // ===================================================================

    #[test]
    fn parse_empty_array() {
        // Empty array
        let src = r#"
workflow a() -> [Size] {
    []
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::Array(elems) => assert!(elems.is_empty(), "expected empty array"),
            other => panic!("Expected Array, got: {other:?}"),
        }

        // Non-empty array
        let src2 = r#"
workflow b() -> [Size] {
    [1, 2, 3]
}
"#;
        let program2 = parse_program(src2).unwrap();
        let wf2 = match &program2.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf2.body {
            Expr::Array(elems) => {
                assert_eq!(elems.len(), 3);
                for (i, elem) in elems.iter().enumerate() {
                    match elem {
                        Expr::SizeLit { value, .. } => assert_eq!(*value, (i as u64) + 1),
                        other => panic!("Expected SizeLit, got: {other:?}"),
                    }
                }
            }
            other => panic!("Expected Array, got: {other:?}"),
        }
    }

    #[test]
    fn parse_string_escapes() {
        let src = r#"
workflow esc() -> String {
    user "line1\nline2\\end\"done"
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::User(Prompt::Lit(lit)) => {
                assert!(lit.value.contains('\n'), "should contain literal newline");
                assert!(lit.value.contains('\\'), "should contain literal backslash");
                assert!(lit.value.contains('"'), "should contain literal quote");
                assert_eq!(lit.value, "line1\nline2\\end\"done");
            }
            other => panic!("Expected User prompt, got: {other:?}"),
        }
    }

    #[test]
    fn parse_size_literals() {
        let src = r#"
workflow sizes() -> Size {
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
                let expected = [0u64, 42, 999999];
                for (i, exp) in expected.iter().enumerate() {
                    match &exprs[i] {
                        Expr::Let { value, .. } => match value.as_ref() {
                            Expr::SizeLit { value: v, .. } => assert_eq!(v, exp),
                            other => panic!("Expected SizeLit, got: {other:?}"),
                        },
                        other => panic!("Expected Let, got: {other:?}"),
                    }
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    // ===================================================================
    // Data structures
    // ===================================================================

    #[test]
    fn parse_nested_record() {
        let src = r#"
workflow nested() -> String {
    let data = { person = { name = "John", age = 42 }, active = true }
    user "ok"
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        let let_expr = match &wf.body {
            Expr::Seq(exprs) => &exprs[0],
            other => panic!("Expected Seq, got: {other:?}"),
        };
        match let_expr {
            Expr::Let { value, .. } => match value.as_ref() {
                Expr::Record(fields) => {
                    assert_eq!(fields.len(), 2);
                    assert_eq!(fields[0].name.name, "person");
                    assert_eq!(fields[1].name.name, "active");
                    match &fields[0].value {
                        Expr::Record(inner) => {
                            assert_eq!(inner.len(), 2);
                            assert_eq!(inner[0].name.name, "name");
                            assert_eq!(inner[1].name.name, "age");
                        }
                        other => panic!("Expected inner Record, got: {other:?}"),
                    }
                    match &fields[1].value {
                        Expr::BoolLit { value: v, .. } => assert!(*v),
                        other => panic!("Expected BoolLit(true), got: {other:?}"),
                    }
                }
                other => panic!("Expected Record, got: {other:?}"),
            },
            other => panic!("Expected Let, got: {other:?}"),
        }
    }

    #[test]
    fn parse_record_update() {
        let src = r#"
workflow upd() -> String {
    let person = { name = "John", age = 42 }
    let updated = { person | name = "Jane" }
    user "ok"
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        let updated_let = match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 3);
                &exprs[1]
            }
            other => panic!("Expected Seq, got: {other:?}"),
        };
        match updated_let {
            Expr::Let { value, .. } => match value.as_ref() {
                Expr::RecordUpdate { base, updates } => {
                    match base.as_ref() {
                        Expr::Var(id) => assert_eq!(id.name, "person"),
                        other => panic!("Expected Var base, got: {other:?}"),
                    }
                    assert_eq!(updates.len(), 1);
                    assert_eq!(updates[0].name.name, "name");
                    match &updates[0].value {
                        Expr::StringLit(s) => assert_eq!(s.value, "Jane"),
                        other => panic!("Expected StringLit, got: {other:?}"),
                    }
                }
                other => panic!("Expected RecordUpdate, got: {other:?}"),
            },
            other => panic!("Expected Let, got: {other:?}"),
        }
    }

    #[test]
    fn parse_array_of_records() {
        let src = r#"
workflow arr_rec() -> [Size] {
    [{ x = 1 }, { x = 2 }]
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        match &wf.body {
            Expr::Array(elems) => {
                assert_eq!(elems.len(), 2);
                for (i, elem) in elems.iter().enumerate() {
                    match elem {
                        Expr::Record(fields) => {
                            assert_eq!(fields.len(), 1);
                            assert_eq!(fields[0].name.name, "x");
                            match &fields[0].value {
                                Expr::SizeLit { value, .. } => {
                                    assert_eq!(*value, (i as u64) + 1);
                                }
                                other => panic!("Expected SizeLit, got: {other:?}"),
                            }
                        }
                        other => panic!("Expected Record, got: {other:?}"),
                    }
                }
            }
            other => panic!("Expected Array, got: {other:?}"),
        }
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

    #[test]
    fn parse_chained_field_access() {
        let src = r#"
workflow chain() -> String {
    let o = { a = { b = { c = "deep" } } }
    o.a.b.c
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        let access = match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 2);
                &exprs[1]
            }
            other => panic!("Expected Seq, got: {other:?}"),
        };
        // o.a.b.c => FieldAccess(FieldAccess(FieldAccess(Var(o), a), b), c)
        match access {
            Expr::FieldAccess { field, base } => {
                assert_eq!(field.name, "c");
                match base.as_ref() {
                    Expr::FieldAccess { field, base } => {
                        assert_eq!(field.name, "b");
                        match base.as_ref() {
                            Expr::FieldAccess { field, base } => {
                                assert_eq!(field.name, "a");
                                match base.as_ref() {
                                    Expr::Var(v) => assert_eq!(v.name, "o"),
                                    other => panic!("Expected Var, got: {other:?}"),
                                }
                            }
                            other => panic!("Expected FieldAccess, got: {other:?}"),
                        }
                    }
                    other => panic!("Expected FieldAccess, got: {other:?}"),
                }
            }
            other => panic!("Expected FieldAccess, got: {other:?}"),
        }
    }

    #[test]
    fn parse_index_access() {
        let src = r#"
workflow idx() -> Size {
    let arr = [10, 20, 30]
    arr[0]
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        let idx = match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 2);
                &exprs[1]
            }
            other => panic!("Expected Seq, got: {other:?}"),
        };
        match idx {
            Expr::Index { base, index } => {
                match base.as_ref() {
                    Expr::Var(v) => assert_eq!(v.name, "arr"),
                    other => panic!("Expected Var, got: {other:?}"),
                }
                match index.as_ref() {
                    Expr::SizeLit { value: 0, .. } => {}
                    other => panic!("Expected SizeLit(0), got: {other:?}"),
                }
            }
            other => panic!("Expected Index, got: {other:?}"),
        }
    }

    #[test]
    fn parse_field_then_index() {
        let src = r#"
workflow mixed() -> String {
    let data = { items = [{ name = "a" }, { name = "b" }] }
    data.items[0].name
}
"#;
        let program = parse_program(src).unwrap();
        let wf = match &program.declarations[0] {
            Declaration::Workflow(wf) => wf,
            _ => panic!("Expected workflow"),
        };
        let expr = match &wf.body {
            Expr::Seq(exprs) => {
                assert_eq!(exprs.len(), 2);
                &exprs[1]
            }
            other => panic!("Expected Seq, got: {other:?}"),
        };
        // data.items[0].name
        match expr {
            Expr::FieldAccess { field, base } => {
                assert_eq!(field.name, "name");
                match base.as_ref() {
                    Expr::Index { base: ib, index } => {
                        match index.as_ref() {
                            Expr::SizeLit { value: 0, .. } => {}
                            other => panic!("Expected SizeLit(0), got: {other:?}"),
                        }
                        match ib.as_ref() {
                            Expr::FieldAccess { field, base } => {
                                assert_eq!(field.name, "items");
                                match base.as_ref() {
                                    Expr::Var(v) => assert_eq!(v.name, "data"),
                                    other => panic!("Expected Var, got: {other:?}"),
                                }
                            }
                            other => panic!("Expected FieldAccess, got: {other:?}"),
                        }
                    }
                    other => panic!("Expected Index, got: {other:?}"),
                }
            }
            other => panic!("Expected FieldAccess, got: {other:?}"),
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
        user "yes"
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
            user "inner"
        } else {
            user "inner else"
        }
    } else {
        user "outer else"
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
workflow semi() -> Size {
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
    user "hello"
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
            Expr::User(Prompt::Lit(s)) => assert_eq!(s.value, "hello"),
            other => panic!("Expected User, got: {other:?}"),
        }
    }

    #[test]
    fn parse_inline_comment() {
        let src = r#"
workflow inlined() -> Size {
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
                            Expr::SizeLit { value: 42, .. } => {}
                            other => panic!("Expected SizeLit(42), got: {other:?}"),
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
    user "I am first"
}

workflow second() -> Size {
    42
}

workflow third(x: Bool) -> String {
    if (x) { user "yes" } else { user "no" }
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
type Config = { debug: Bool, count: Size }

workflow run(cfg: Config) -> String {
    if (cfg.debug) {
        user "debug mode"
    } else {
        user "normal mode"
    }
}
"#;
        let program = parse_program(src).unwrap();
        assert_eq!(program.declarations.len(), 2);
        match &program.declarations[0] {
            Declaration::Type(td) => {
                assert_eq!(td.name.name, "Config");
                match &td.ty {
                    Type::Record(fields) => {
                        assert_eq!(fields.len(), 2);
                        assert_eq!(fields[0].name.name, "debug");
                        assert_eq!(fields[1].name.name, "count");
                    }
                    other => panic!("Expected Record type, got: {other:?}"),
                }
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
                assert_eq!(p.value, "my_agent");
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
    user "Hello {name}, you are {age}"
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
            Expr::User(Prompt::Lit(s)) => {
                assert_eq!(s.value, "Hello {name}, you are {age}");
                assert!(s.value.contains("{name}"));
                assert!(s.value.contains("{age}"));
            }
            other => panic!("Expected User prompt, got: {other:?}"),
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
workflow mutate() -> Size {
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
                            Expr::SizeLit { value: 1, .. } => {}
                            other => panic!("Expected SizeLit(1), got: {other:?}"),
                        }
                    }
                    other => panic!("Expected Let, got: {other:?}"),
                }
                // x = 2
                match &exprs[1] {
                    Expr::Assign { target, value } => {
                        assert_eq!(target.name, "x");
                        match value.as_ref() {
                            Expr::SizeLit { value: 2, .. } => {}
                            other => panic!("Expected SizeLit(2), got: {other:?}"),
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
workflow bad() -> Size {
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
workflow bad2() -> Size {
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
workflow bad3() -> Size {
    let let = 1
    let
}
"#;
        assert!(
            parse_program(src3).is_err(),
            "Using reserved word 'let' as identifier should fail"
        );
    }

    // ----- Field / index assignment tests -----

    #[test]
    fn parse_field_assignment() {
        let src = r#"
workflow f() -> String {
    var person = { name = "John" }
    person.name = "Jane"
    person.name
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
                // person.name = "Jane"
                match &exprs[1] {
                    Expr::FieldAssign { base, field, value } => {
                        match base.as_ref() {
                            Expr::Var(v) => assert_eq!(v.name, "person"),
                            other => panic!("Expected Var(person), got: {other:?}"),
                        }
                        assert_eq!(field.name, "name");
                        match value.as_ref() {
                            Expr::StringLit(s) => assert_eq!(s.value, "Jane"),
                            other => panic!("Expected StringLit, got: {other:?}"),
                        }
                    }
                    other => panic!("Expected FieldAssign, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    #[test]
    fn parse_index_assignment() {
        let src = r#"
workflow f() -> Size {
    var arr = [1, 2, 3]
    arr[0] = 42
    arr[0]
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
                // arr[0] = 42
                match &exprs[1] {
                    Expr::IndexAssign { base, index, value } => {
                        match base.as_ref() {
                            Expr::Var(v) => assert_eq!(v.name, "arr"),
                            other => panic!("Expected Var(arr), got: {other:?}"),
                        }
                        match index.as_ref() {
                            Expr::SizeLit { value: 0, .. } => {}
                            other => panic!("Expected SizeLit(0), got: {other:?}"),
                        }
                        match value.as_ref() {
                            Expr::SizeLit { value: 42, .. } => {}
                            other => panic!("Expected SizeLit(42), got: {other:?}"),
                        }
                    }
                    other => panic!("Expected IndexAssign, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    #[test]
    fn parse_nested_field_assignment() {
        let src = r#"
workflow f() -> String {
    var person = { name = "John", address = { city = "SF" } }
    person.address.city = "NYC"
    person.address.city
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
                // person.address.city = "NYC"
                match &exprs[1] {
                    Expr::FieldAssign { base, field, value } => {
                        // base should be FieldAccess { base: Var("person"), field: "address" }
                        match base.as_ref() {
                            Expr::FieldAccess { base: inner_base, field: inner_field } => {
                                match inner_base.as_ref() {
                                    Expr::Var(v) => assert_eq!(v.name, "person"),
                                    other => panic!("Expected Var(person), got: {other:?}"),
                                }
                                assert_eq!(inner_field.name, "address");
                            }
                            other => panic!("Expected FieldAccess, got: {other:?}"),
                        }
                        assert_eq!(field.name, "city");
                        match value.as_ref() {
                            Expr::StringLit(s) => assert_eq!(s.value, "NYC"),
                            other => panic!("Expected StringLit, got: {other:?}"),
                        }
                    }
                    other => panic!("Expected FieldAssign, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    #[test]
    fn parse_mixed_field_index_assignment() {
        // person.friends[0].name = "Bob"
        let src = r#"
workflow f() -> String {
    var person = { friends = [{ name = "Alice" }] }
    person.friends[0].name = "Bob"
    person.friends[0].name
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
                // person.friends[0].name = "Bob"
                match &exprs[1] {
                    Expr::FieldAssign { base, field, value } => {
                        assert_eq!(field.name, "name");
                        // base should be Index { base: FieldAccess { base: Var("person"), field: "friends" }, index: 0 }
                        match base.as_ref() {
                            Expr::Index { base: idx_base, index } => {
                                match idx_base.as_ref() {
                                    Expr::FieldAccess { base: fa_base, field: fa_field } => {
                                        match fa_base.as_ref() {
                                            Expr::Var(v) => assert_eq!(v.name, "person"),
                                            other => panic!("Expected Var, got: {other:?}"),
                                        }
                                        assert_eq!(fa_field.name, "friends");
                                    }
                                    other => panic!("Expected FieldAccess, got: {other:?}"),
                                }
                                match index.as_ref() {
                                    Expr::SizeLit { value: 0, .. } => {}
                                    other => panic!("Expected SizeLit(0), got: {other:?}"),
                                }
                            }
                            other => panic!("Expected Index, got: {other:?}"),
                        }
                        match value.as_ref() {
                            Expr::StringLit(s) => assert_eq!(s.value, "Bob"),
                            other => panic!("Expected StringLit, got: {other:?}"),
                        }
                    }
                    other => panic!("Expected FieldAssign, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    #[test]
    fn parse_field_access_no_assign_still_works() {
        // Make sure plain field access (person.name) still works
        let src = r#"
workflow f() -> String {
    let person = { name = "John" }
    person.name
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
                match &exprs[1] {
                    Expr::FieldAccess { base, field } => {
                        match base.as_ref() {
                            Expr::Var(v) => assert_eq!(v.name, "person"),
                            other => panic!("Expected Var, got: {other:?}"),
                        }
                        assert_eq!(field.name, "name");
                    }
                    other => panic!("Expected FieldAccess, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }

    #[test]
    fn parse_field_access_in_comparison() {
        // Make sure person.name == "John" still works (not parsed as assignment)
        let src = r#"
workflow f() -> Bool {
    let person = { name = "John" }
    person.name == "John"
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
                match &exprs[1] {
                    Expr::Eq(_, _) => {} // correct — it's a comparison
                    other => panic!("Expected Eq, got: {other:?}"),
                }
            }
            other => panic!("Expected Seq, got: {other:?}"),
        }
    }
}
