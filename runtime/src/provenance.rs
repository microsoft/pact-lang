//! Provenance tracking for tool/agent call results.
//!
//! Records which tool or agent produced each variable and what dependencies
//! (via `{var}` interpolation) were used in the prompt, enabling causal-chain
//! queries for self-healing schema retry logic.

use std::collections::{HashMap, HashSet};

use serde_json::Value as JsonValue;
use syntax::{Expr, Prompt};

use crate::interpolation;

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

/// Record provenance when a tool/agent call result is bound to a variable.
///
/// If `value_expr` is a `Tool` or `Agent` expression, records the prompt text,
/// the principal, and which variables were referenced via `{var}` interpolation.
pub fn record(
    provenance: &mut HashMap<String, ToolProvenance>,
    var_name: &str,
    value_expr: &Expr,
    env: &HashMap<String, (JsonValue, bool)>,
) {
    let (prompt_str, principal) = match value_expr {
        Expr::Tool { prompt, principal } => {
            let p = principal.as_ref().map(|l| l.value.clone());
            (Some(prompt), p)
        }
        Expr::Agent { prompt, principal } => {
            let p = principal.as_ref().map(|l| l.value.clone());
            (Some(prompt), p)
        }
        _ => return,
    };

    if let Some(prompt) = prompt_str {
        let raw = match prompt {
            Prompt::Lit(lit) => &lit.value,
        };
        let (_, deps) = interpolation::interpolate_tracking(raw, env);
        provenance.insert(
            var_name.to_string(),
            ToolProvenance {
                prompt: raw.clone(),
                principal,
                depends_on: deps,
            },
        );
    }
}

/// Get the causal chain of tool calls that contributed to a variable.
///
/// Returns variables ordered from most proximate to most distant cause.
pub fn causal_chain(provenance: &HashMap<String, ToolProvenance>, var_name: &str) -> Vec<String> {
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    collect_causes(provenance, var_name, &mut chain, &mut visited);
    chain
}

fn collect_causes(
    provenance: &HashMap<String, ToolProvenance>,
    var_name: &str,
    chain: &mut Vec<String>,
    visited: &mut HashSet<String>,
) {
    if !visited.insert(var_name.to_string()) {
        return;
    }
    if let Some(prov) = provenance.get(var_name) {
        chain.push(var_name.to_string());
        for dep in &prov.depends_on {
            collect_causes(provenance, dep, chain, visited);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_ignores_non_tool_exprs() {
        let mut prov = HashMap::new();
        let env = HashMap::new();
        let expr = Expr::Var(syntax::Ident {
            name: "x".to_string(),
            span: syntax::Span { start: 0, end: 1 },
        });
        record(&mut prov, "x", &expr, &env);
        assert!(prov.is_empty());
    }

    #[test]
    fn record_tool_expr() {
        let mut prov = HashMap::new();
        let env = HashMap::new();
        let expr = Expr::Tool {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "summarize {doc}".to_string(),
                span: syntax::Span { start: 0, end: 15 },
            }),
            principal: Some(syntax::LitStr {
                value: "gpt-4".to_string(),
                span: syntax::Span { start: 0, end: 5 },
            }),
        };
        record(&mut prov, "summary", &expr, &env);

        let entry = prov.get("summary").expect("should have provenance entry");
        assert_eq!(entry.prompt, "summarize {doc}");
        assert_eq!(entry.principal.as_deref(), Some("gpt-4"));
        assert_eq!(entry.depends_on, vec!["doc".to_string()]);
    }

    #[test]
    fn record_agent_expr() {
        let mut prov = HashMap::new();
        let env = HashMap::new();
        let expr = Expr::Agent {
            prompt: Prompt::Lit(syntax::LitStr {
                value: "analyze {data}".to_string(),
                span: syntax::Span { start: 0, end: 14 },
            }),
            principal: None,
        };
        record(&mut prov, "result", &expr, &env);

        let entry = prov.get("result").expect("should have provenance entry");
        assert_eq!(entry.prompt, "analyze {data}");
        assert!(entry.principal.is_none());
        assert_eq!(entry.depends_on, vec!["data".to_string()]);
    }

    #[test]
    fn causal_chain_empty() {
        let prov = HashMap::new();
        assert!(causal_chain(&prov, "x").is_empty());
    }

    #[test]
    fn causal_chain_single() {
        let mut prov = HashMap::new();
        prov.insert("a".to_string(), ToolProvenance {
            prompt: "do something".to_string(),
            principal: None,
            depends_on: vec![],
        });
        assert_eq!(causal_chain(&prov, "a"), vec!["a".to_string()]);
    }

    #[test]
    fn causal_chain_transitive() {
        let mut prov = HashMap::new();
        prov.insert("c".to_string(), ToolProvenance {
            prompt: "use {b}".to_string(),
            principal: None,
            depends_on: vec!["b".to_string()],
        });
        prov.insert("b".to_string(), ToolProvenance {
            prompt: "use {a}".to_string(),
            principal: None,
            depends_on: vec!["a".to_string()],
        });
        prov.insert("a".to_string(), ToolProvenance {
            prompt: "start".to_string(),
            principal: None,
            depends_on: vec![],
        });
        let chain = causal_chain(&prov, "c");
        assert_eq!(chain, vec!["c".to_string(), "b".to_string(), "a".to_string()]);
    }

    #[test]
    fn causal_chain_handles_cycles() {
        let mut prov = HashMap::new();
        prov.insert("a".to_string(), ToolProvenance {
            prompt: "use {b}".to_string(),
            principal: None,
            depends_on: vec!["b".to_string()],
        });
        prov.insert("b".to_string(), ToolProvenance {
            prompt: "use {a}".to_string(),
            principal: None,
            depends_on: vec!["a".to_string()],
        });
        let chain = causal_chain(&prov, "a");
        // Both should appear, but no infinite loop
        assert_eq!(chain.len(), 2);
        assert!(chain.contains(&"a".to_string()));
        assert!(chain.contains(&"b".to_string()));
    }
}
