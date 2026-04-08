//! Policy specification types and parsing.

use serde::{Deserialize, Serialize};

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
    
    /// Match specific node type
    NodeType {
        node_type: String,  // "user", "tool", "agent"
    },
    
    /// Match specific node ID
    NodeId {
        node_id: usize,
    },
    
    /// Match any of multiple patterns
    AnyOf {
        patterns: Vec<PrincipalPattern>,
    },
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


/// The set of valid action type strings recognized by the system.
const VALID_ACTION_TYPES: &[&str] = &[
    "any", "execute_tool", "read_file", "write_file", "invoke_agent",
];

impl PolicySpec {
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

    /// Collect all principal names (node_type values) defined across all policy rules.
    pub fn defined_principals(&self) -> Vec<String> {
        let mut principals = Vec::new();
        for policy in &self.policies {
            Self::collect_principals(&policy.principal, &mut principals);
        }
        principals.sort();
        principals.dedup();
        principals
    }

    fn collect_principals(pattern: &PrincipalPattern, out: &mut Vec<String>) {
        match pattern {
            PrincipalPattern::Any => {}
            PrincipalPattern::NodeType { node_type } => {
                out.push(node_type.clone());
            }
            PrincipalPattern::NodeId { .. } => {}
            PrincipalPattern::AnyOf { patterns } => {
                for p in patterns {
                    Self::collect_principals(p, out);
                }
            }
        }
    }
}
