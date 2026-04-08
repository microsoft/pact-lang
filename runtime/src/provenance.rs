//! Provenance tracking for tool/agent call results.
//!
//! Records which tool or agent produced each variable and what dependencies
//! (via `{var}` interpolation) were used in the prompt, enabling causal-chain
//! queries for self-healing schema retry logic.

use syntax::{Expr, PrincipalRef, Prompt};

use crate::interpolation::{self, VarLookup};

/// Provenance of a tool-generated value.
#[derive(Debug, Clone)]
pub struct ToolProvenance {
    /// The original prompt sent to the tool.
    pub prompt: String,
    /// The principal (tool name / agent name).
    pub principal: Option<String>,
    /// Variables referenced in the prompt via `{var}` interpolation.
    pub depends_on: Vec<String>,
}

/// Build provenance when a tool/agent call result is bound to a variable.
///
/// If `value_expr` is a `Tool` or `Agent` expression, returns the provenance
/// entry with the prompt text, principal, and referenced variables.
/// The caller is responsible for storing the result.
pub fn record(
    value_expr: &Expr,
    env: &impl VarLookup,
) -> Option<ToolProvenance> {
    let (prompt_node, principal_ref) = match value_expr {
        Expr::Tool { prompt, principal } => (Some(prompt), principal.as_ref()),
        Expr::Agent { prompt, principal } => (Some(prompt), principal.as_ref()),
        _ => return None,
    };

    let principal = principal_ref.map(|p| match p {
        PrincipalRef::Lit(lit) => lit.value.clone(),
        PrincipalRef::Var(ident) => ident.name.clone(),
    });

    prompt_node.map(|prompt| {
        let raw = match prompt {
            Prompt::Lit(lit) => &lit.value,
        };
        let (_, deps) = interpolation::interpolate_tracking(raw, env);
        ToolProvenance {
            prompt: raw.clone(),
            principal,
            depends_on: deps,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use serde_json::Value as JsonValue;

    fn empty_env() -> HashMap<String, (JsonValue, bool)> {
        HashMap::new()
    }

    #[test]
    fn record_ignores_non_tool_exprs() {
        let env = empty_env();
        let expr = Expr::Var(syntax::Ident {
            name: "x".to_string(),
            span: syntax::Span { start: 0, end: 1 },
        });
        let result = record(&expr, &env);
        assert!(result.is_none());
    }

    #[test]
    fn record_tool_expr() {
        let env = empty_env();
        let expr = Expr::Tool {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "summarize {doc}".to_string(),
                span: syntax::Span { start: 0, end: 15 },
                parts: vec![],
            }),
            principal: Some(PrincipalRef::Lit(syntax::LitStr {
                value: "gpt-4".to_string(),
                span: syntax::Span { start: 0, end: 5 },
                parts: vec![],
            })),
        };
        let entry = record(&expr, &env).expect("should have provenance entry");
        assert_eq!(entry.prompt, "summarize {doc}");
        assert_eq!(entry.principal.as_deref(), Some("gpt-4"));
        assert_eq!(entry.depends_on, vec!["doc".to_string()]);
    }

    #[test]
    fn record_agent_expr() {
        let env = empty_env();
        let expr = Expr::Agent {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "analyze {data}".to_string(),
                span: syntax::Span { start: 0, end: 14 },
                parts: vec![],
            }),
            principal: None,
        };
        let entry = record(&expr, &env).expect("should have provenance entry");
        assert_eq!(entry.prompt, "analyze {data}");
        assert!(entry.principal.is_none());
        assert_eq!(entry.depends_on, vec!["data".to_string()]);
    }
}
