//! Policy specification types and parsing.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A complete policy specification file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicySpec {
    /// Schema version for future compatibility
    #[serde(default = "default_version")]
    pub version: String,
    
    /// List of policy rules
    pub policies: Vec<Policy>,
    
    /// Global enforcement configuration
    #[serde(default)]
    pub enforcement: EnforcementConfig,
}

fn default_version() -> String {
    "1.0".to_string()
}

/// A single policy rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    /// Unique policy identifier
    pub id: String,
    
    /// Human-readable description
    #[serde(default)]
    pub description: String,
    
    /// Effect: permit or forbid
    pub effect: Effect,
    
    /// Principal pattern (who)
    pub principal: PrincipalPattern,
    
    /// Action pattern (what)
    pub action: ActionPattern,
    
    /// Resource pattern (on what)
    pub resource: ResourcePattern,
    
    /// Optional conditions
    #[serde(default)]
    pub conditions: Vec<Condition>,
}

/// Policy effect: permit or forbid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Permit,
    Forbid,
}

/// Pattern matching principals (who).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PrincipalPattern {
    /// Match any principal
    Any,

    /// Match a specific role string (e.g. "analyst", "admin", "auditor")
    Role {
        name: String,
    },

    /// Match any of multiple patterns
    AnyOf {
        #[serde(deserialize_with = "deserialize_principal_patterns")]
        patterns: Vec<PrincipalPattern>,
    },
}

/// Custom deserializer that accepts both `[{"type":"role","name":"x"}]` (correct)
/// and `["x","y"]` (bare strings from LLMs) as principal patterns.
fn deserialize_principal_patterns<'de, D>(deserializer: D) -> Result<Vec<PrincipalPattern>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: Vec<serde_json::Value> = Vec::deserialize(deserializer)?;
    let mut patterns = Vec::new();
    for item in raw {
        match item {
            serde_json::Value::String(name) => {
                patterns.push(PrincipalPattern::Role { name });
            }
            other => {
                let p: PrincipalPattern = serde_json::from_value(other)
                    .map_err(serde::de::Error::custom)?;
                patterns.push(p);
            }
        }
    }
    Ok(patterns)
}

/// Pattern matching actions (what).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionPattern {
    /// Match any action
    Any,
    
    /// Match specific action type
    ActionType {
        action: String,  // "read_file", "write_file", "invoke_agent", "execute_tool"
    },
    
    /// Match file read operations
    ReadFile,
    
    /// Match file write operations
    WriteFile,
    
    /// Match agent invocations
    InvokeAgent,
    
    /// Match tool executions
    ExecuteTool,
    
    /// Match any of multiple patterns
    AnyOf {
        patterns: Vec<ActionPattern>,
    },
}

/// Pattern matching resources (what).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResourcePattern {
    /// Match any resource
    Any,
    
    /// Match any of multiple patterns
    AnyOf {
        patterns: Vec<ResourcePattern>,
    },
}

/// Optional condition on a policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    /// Check if action description/command matches pattern
    FileMatches {
        pattern: String,
    },
    
    /// Logical AND of conditions
    And {
        conditions: Vec<Condition>,
    },
    
    /// Logical OR of conditions
    Or {
        conditions: Vec<Condition>,
    },
    
    /// Logical NOT
    Not {
        condition: Box<Condition>,
    },
}

/// Global enforcement configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnforcementConfig {
    /// Enforcement mode
    #[serde(default = "default_mode")]
    pub mode: EnforcementMode,
    
    /// Fail immediately on first violation
    #[serde(default = "default_fail_fast")]
    pub fail_fast: bool,
    
    /// Default effect when no policy matches
    #[serde(default = "default_default_effect")]
    pub default_effect: Effect,
}

fn default_mode() -> EnforcementMode {
    EnforcementMode::Strict
}

fn default_fail_fast() -> bool {
    true
}

fn default_default_effect() -> Effect {
    Effect::Forbid  // Deny by default (secure default)
}

impl Default for EnforcementConfig {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            fail_fast: default_fail_fast(),
            default_effect: default_default_effect(),
        }
    }
}

/// Enforcement mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnforcementMode {
    /// Enforce policies strictly (reject violations)
    Strict,
    
    /// Log violations but allow execution
    Audit,
    
    /// Policies disabled
    Disabled,
}


impl PolicySpec {
    /// Normalize an LLM-generated policy spec so it works with the Cedar engine.
    ///
    /// Fixes common LLM mistakes:
    /// 1. Forces all action types to `Any` (runtime only uses ExecuteTool,
    ///    so specific types like read_file/write_file never match).
    /// 2. Strips glob syntax from file_matches patterns (`**/*salary*` → `salary`).
    /// 3. Expands `AnyOf` principal patterns into separate per-role policies.
    pub fn normalize(mut self) -> Self {
        let mut expanded = Vec::new();
        for mut policy in self.policies.drain(..) {
            // Sanitize conditions (extract keywords from globs/regexes)
            Self::normalize_conditions(&mut policy.conditions);
            // Force action to Any only when conditions provide specificity.
            // Without conditions, keeping the original action avoids turning
            // a targeted forbid into a blanket deny-all.
            if !policy.conditions.is_empty() {
                policy.action = ActionPattern::Any;
            }

            // Expand AnyOf into individual role policies
            match &policy.principal {
                PrincipalPattern::AnyOf { patterns } => {
                    for p in patterns {
                        let mut clone = policy.clone();
                        clone.principal = p.clone();
                        clone.id = format!("{}-{}", policy.id, match p {
                            PrincipalPattern::Role { name } => name.as_str(),
                            _ => "any",
                        });
                        expanded.push(clone);
                    }
                }
                _ => expanded.push(policy),
            }
        }
        self.policies = expanded;
        self
    }

    /// Normalize conditions: extract clean keywords from whatever pattern the
    /// LLM generated (globs, regexes, etc.) since Cedar `like` only does `*` wildcards.
    fn normalize_conditions(conditions: &mut Vec<Condition>) {
        let mut replacement = Vec::new();
        for cond in conditions.drain(..) {
            match cond {
                Condition::FileMatches { pattern } => {
                    let keywords = Self::extract_keywords(&pattern);
                    if keywords.len() <= 1 {
                        replacement.push(Condition::FileMatches {
                            pattern: keywords.into_iter().next().unwrap_or(pattern),
                        });
                    } else {
                        // Multiple keywords → Or condition
                        replacement.push(Condition::Or {
                            conditions: keywords
                                .into_iter()
                                .map(|k| Condition::FileMatches { pattern: k })
                                .collect(),
                        });
                    }
                }
                Condition::Or { mut conditions } => {
                    Self::normalize_conditions(&mut conditions);
                    replacement.push(Condition::Or { conditions });
                }
                Condition::And { mut conditions } => {
                    Self::normalize_conditions(&mut conditions);
                    replacement.push(Condition::And { conditions });
                }
                Condition::Not { condition } => {
                    let mut v = vec![*condition];
                    Self::normalize_conditions(&mut v);
                    replacement.push(Condition::Not {
                        condition: Box::new(v.into_iter().next().unwrap()),
                    });
                }
            }
        }
        *conditions = replacement;
    }

    /// Extract clean keywords from a pattern that may contain globs, regex, or
    /// other syntax the LLM hallucinated.  Returns simple alphanumeric words
    /// suitable for Cedar's `like "*keyword*"` matching.
    ///
    /// Examples:
    /// - `"salary"` → `["salary"]`
    /// - `"**/*salar*"` → `["salar"]`
    /// - `"(?i).*(unblind|treatment[_-]?assignment).*"` → `["unblind", "treatment", "assignment"]`
    fn extract_keywords(pattern: &str) -> Vec<String> {
        // Split on anything that isn't alphanumeric or underscore
        let words: Vec<String> = pattern
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .map(|w| w.to_lowercase())
            .filter(|w| w.len() >= 4)
            // Filter out regex noise like "i" from (?i)
            .filter(|w| !matches!(w.as_str(), "true" | "false" | "null" | "type" | "file"))
            .collect();

        // Deduplicate while preserving order
        let mut seen = HashSet::new();
        let unique: Vec<String> = words
            .into_iter()
            .filter(|w| seen.insert(w.clone()))
            .collect();

        if unique.is_empty() {
            // Last resort: strip all non-alphanumeric and return the whole thing
            let fallback: String = pattern.chars().filter(|c| c.is_alphanumeric()).collect();
            if fallback.is_empty() {
                vec![pattern.to_string()]
            } else {
                vec![fallback]
            }
        } else {
            unique
        }
    }
}

/// The set of valid action type strings recognized by the system.
const VALID_ACTION_TYPES: &[&str] = &[
    "any", "execute_tool", "read_file", "write_file", "invoke_agent",
];

impl PolicySpec {
    /// Return a JSON Schema describing the expected shape of a PolicySpec value.
    ///
    /// This schema is passed to the Copilot SDK `parameters_schema` so the LLM
    /// knows how to structure its output when generating a policy.
    pub fn json_schema() -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "required": ["policies"],
            "properties": {
                "version": { "type": "string", "default": "1.0" },
                "policies": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "required": ["id", "effect", "principal", "action", "resource"],
                        "properties": {
                            "id": { "type": "string" },
                            "description": { "type": "string" },
                            "effect": { "type": "string", "enum": ["permit", "forbid"] },
                            "principal": {
                                "oneOf": [
                                    {
                                        "type": "object",
                                        "properties": { "type": { "const": "any" } },
                                        "required": ["type"]
                                    },
                                    {
                                        "type": "object",
                                        "properties": {
                                            "type": { "const": "role" },
                                            "name": { "type": "string" }
                                        },
                                        "required": ["type", "name"]
                                    },
                                    {
                                        "type": "object",
                                        "properties": {
                                            "type": { "const": "any_of" },
                                            "patterns": { "type": "array" }
                                        },
                                        "required": ["type", "patterns"]
                                    }
                                ]
                            },
                            "action": {
                                "oneOf": [
                                    {
                                        "type": "object",
                                        "properties": { "type": { "const": "any" } },
                                        "required": ["type"]
                                    },
                                    {
                                        "type": "object",
                                        "properties": {
                                            "type": { "type": "string", "enum": ["execute_tool", "read_file", "write_file", "invoke_agent"] }
                                        },
                                        "required": ["type"]
                                    }
                                ]
                            },
                            "resource": {
                                "type": "object",
                                "properties": { "type": { "const": "any" } },
                                "required": ["type"]
                            },
                            "conditions": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "required": ["type"],
                                    "properties": {
                                        "type": { "type": "string", "enum": ["file_matches", "and", "or", "not"] },
                                        "pattern": { "type": "string" },
                                        "conditions": { "type": "array" },
                                        "condition": { "type": "object" }
                                    }
                                }
                            }
                        }
                    }
                },
                "enforcement": {
                    "type": "object",
                    "properties": {
                        "mode": { "type": "string", "enum": ["strict", "audit", "disabled"] },
                        "fail_fast": { "type": "boolean" },
                        "default_effect": { "type": "string", "enum": ["permit", "forbid"] }
                    }
                }
            }
        })
    }

    /// Load policy spec from JSON file.
    pub fn from_file(path: impl AsRef<std::path::Path>) -> Result<Self, Box<dyn std::error::Error>> {
        let json = std::fs::read_to_string(path)?;
        let spec = serde_json::from_str(&json)?;
        Ok(spec)
    }

    /// Load policy spec from JSON string.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// Check if the spec contains a deny-all rule: a `forbid` with
    /// principal=any, action=any, resource=any and no conditions.
    /// Such a rule would block all subsequent operations in the workflow.
    pub fn has_deny_all(&self) -> Option<&str> {
        for policy in &self.policies {
            if policy.effect == Effect::Forbid
                && matches!(policy.principal, PrincipalPattern::Any)
                && matches!(policy.action, ActionPattern::Any)
                && matches!(policy.resource, ResourcePattern::Any)
                && policy.conditions.is_empty()
            {
                return Some(&policy.id);
            }
        }
        None
    }

    /// Validate that all action patterns reference known action types.
    /// Returns the first invalid action string found, or Ok(()).
    pub fn validate_actions(&self) -> Result<(), String> {
        for policy in &self.policies {
            Self::validate_action_pattern(&policy.action, &policy.id)?;
        }
        Ok(())
    }

    fn validate_action_pattern(pattern: &ActionPattern, policy_id: &str) -> Result<(), String> {
        match pattern {
            ActionPattern::Any
            | ActionPattern::ReadFile
            | ActionPattern::WriteFile
            | ActionPattern::InvokeAgent
            | ActionPattern::ExecuteTool => Ok(()),
            ActionPattern::ActionType { action } => {
                if VALID_ACTION_TYPES.contains(&action.as_str()) {
                    Ok(())
                } else {
                    Err(format!(
                        "policy '{}' references unknown action type '{}'. \
                         Valid types: {}",
                        policy_id, action, VALID_ACTION_TYPES.join(", ")
                    ))
                }
            }
            ActionPattern::AnyOf { patterns } => {
                for p in patterns {
                    Self::validate_action_pattern(p, policy_id)?;
                }
                Ok(())
            }
        }
    }

    /// Collect all principal role names defined across all policy rules.
    pub fn defined_principals(&self) -> HashSet<String> {
        let mut principals = HashSet::new();
        for policy in &self.policies {
            Self::collect_principals(&policy.principal, &mut principals);
        }
        principals
    }

    fn collect_principals(pattern: &PrincipalPattern, out: &mut HashSet<String>) {
        match pattern {
            PrincipalPattern::Any => {}
            PrincipalPattern::Role { name } => {
                out.insert(name.clone());
            }
            PrincipalPattern::AnyOf { patterns } => {
                for p in patterns {
                    Self::collect_principals(p, out);
                }
            }
        }
    }
}
