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
        node_type: String,  // "user", "tool", "plugin"
    },
    
    /// Match specific plugin type
    PluginType {
        plugin_type: String,  // "bash", "javascript"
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
        action: String,  // "read_file", "write_file", "receive_binding", "invoke_agent", "execute_plugin"
    },
    
    /// Match file read operations
    ReadFile,
    
    /// Match file write operations
    WriteFile,
    
    /// Match binding receives
    ReceiveBinding {
        #[serde(default)]
        binding_name: Option<String>,
    },
    
    /// Match agent invocations
    InvokeAgent,
    
    /// Match plugin executions
    ExecutePlugin {
        #[serde(default)]
        plugin_type: Option<String>,
    },
    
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
    
    /// Match file paths (supports glob patterns)
    File {
        /// Glob patterns to match
        patterns: Vec<String>,
    },
    
    /// Match bindings by name
    Binding {
        #[serde(default)]
        name: Option<String>,
    },
    
    /// Match resources with specific provenance
    WithProvenance {
        /// Must have files from these patterns in provenance
        file_patterns: Vec<String>,
    },
    
    /// Match any of multiple patterns
    AnyOf {
        patterns: Vec<ResourcePattern>,
    },
}

/// Optional condition on a policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    /// Check if file path matches pattern
    FileMatches {
        pattern: String,
    },
    
    /// Check if provenance includes specific files
    ProvenanceIncludes {
        patterns: Vec<String>,
    },
    
    /// Check if binding name matches
    BindingNameMatches {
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
}
