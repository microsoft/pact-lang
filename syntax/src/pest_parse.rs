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

fn build_js_expr(pair: pest::iterators::Pair<Rule>) -> Result<Expr, String> {
    let code_pair = first_inner(pair)?;
    let span = span_of(&code_pair);
    let code = code_pair.as_str().trim().to_string();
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
    let mut inner = pair.into_inner();
    let ident_pair = next_pair(&mut inner, "ident")?;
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
    Ok(LitStr { value, span })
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
}
