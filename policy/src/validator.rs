//! Policy validator - matches triplets against policies to detect violations.

use crate::provenance::DataLineage;
use crate::policy_spec::{
    ActionPattern, Condition, Effect, Policy, PolicySpec, PrincipalPattern, ResourcePattern,
};
use crate::triplet::{Action, AuthTriplet, Principal, Resource};
use glob::Pattern;

/// Result of policy validation
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Access is explicitly permitted
    Permit,
    /// Access is explicitly forbidden
    Forbid { policy_id: String, reason: String },
    /// No policy matched (use default effect)
    NoMatch,
}

/// A policy violation detected during validation
#[derive(Debug, Clone)]
pub struct Violation {
    pub policy_id: String,
    pub triplet: AuthTriplet,
    pub reason: String,
}

/// Validates authorization triplets against policies
pub struct PolicyValidator {
    spec: PolicySpec,
}

impl PolicyValidator {
    pub fn new(spec: PolicySpec) -> Self {
        Self { spec }
    }

    /// Get a reference to the policy spec.
    pub fn spec(&self) -> &PolicySpec {
        &self.spec
    }

    /// Validate a single authorization request at runtime.
    ///
    /// Returns `Ok(())` if the action is allowed, or `Err(Violation)` if forbidden.
    pub fn validate_request(
        &self,
        triplet: &AuthTriplet,
        lineage: &DataLineage,
    ) -> Result<(), Violation> {
        for policy in &self.spec.policies {
            let decision = self.evaluate_policy(triplet, lineage, policy);
            if let Decision::Forbid { policy_id, reason } = decision {
                return Err(Violation {
                    policy_id,
                    triplet: triplet.clone(),
                    reason,
                });
            }
        }
        Ok(())
    }

    /// Evaluate a single triplet against a single policy
    fn evaluate_policy(
        &self,
        triplet: &AuthTriplet,
        lineage: &DataLineage,
        policy: &Policy,
    ) -> Decision {
        // Check if principal matches
        if !self.matches_principal(&triplet.principal, &policy.principal) {
            return Decision::NoMatch;
        }

        // Check if action matches
        if !self.matches_action(&triplet.action, &policy.action) {
            return Decision::NoMatch;
        }

        // Check if resource matches (may query lineage)
        if !self.matches_resource(&triplet.resource, &policy.resource, lineage, triplet) {
            return Decision::NoMatch;
        }

        // Check conditions
        if !self.evaluate_conditions(&policy.conditions, triplet, lineage) {
            return Decision::NoMatch;
        }

        // All patterns matched - apply policy effect
        match policy.effect {
            Effect::Permit => Decision::Permit,
            Effect::Forbid => Decision::Forbid {
                policy_id: policy.id.clone(),
                reason: format!("Policy '{}' forbids this action", policy.id),
            },
        }
    }

    /// Check if principal matches pattern
    fn matches_principal(&self, principal: &Principal, pattern: &PrincipalPattern) -> bool {
        match pattern {
            PrincipalPattern::Any => true,
            PrincipalPattern::NodeType { node_type } => &principal.node_type == node_type,
            PrincipalPattern::PluginType { plugin_type } => {
                principal.plugin_type.as_ref() == Some(plugin_type)
            }
            PrincipalPattern::NodeId { node_id } => principal.node_id == *node_id,
            PrincipalPattern::AnyOf { patterns } => patterns
                .iter()
                .any(|p| self.matches_principal(principal, p)),
        }
    }

    /// Check if action matches pattern
    fn matches_action(&self, action: &Action, pattern: &ActionPattern) -> bool {
        match pattern {
            ActionPattern::Any => true,
            ActionPattern::ActionType { action: action_type } => match (action, action_type.as_str()) {
                (Action::ReceiveBinding { .. }, "receive_binding") => true,
                (Action::ReadFile { .. }, "read_file") => true,
                (Action::WriteFile { .. }, "write_file") => true,
                (Action::ExecutePlugin { .. }, "execute_plugin") => true,
                (Action::InvokeAgent { .. }, "invoke_agent") => true,
                _ => false,
            },
            ActionPattern::ReadFile => matches!(action, Action::ReadFile { .. }),
            ActionPattern::WriteFile => matches!(action, Action::WriteFile { .. }),
            ActionPattern::ReceiveBinding { binding_name } => match action {
                Action::ReceiveBinding {
                    binding_name: name, ..
                } => {
                    if let Some(pattern_name) = binding_name {
                        name == pattern_name
                    } else {
                        true // Any binding
                    }
                }
                _ => false,
            },
            ActionPattern::InvokeAgent => matches!(action, Action::InvokeAgent { .. }),
            ActionPattern::ExecutePlugin { plugin_type } => match action {
                Action::ExecutePlugin {
                    plugin_type: pt, ..
                } => {
                    if let Some(pattern_type) = plugin_type {
                        pt == pattern_type
                    } else {
                        true // Any plugin
                    }
                }
                _ => false,
            },
            ActionPattern::AnyOf { patterns } => {
                patterns.iter().any(|p| self.matches_action(action, p))
            }
        }
    }

    /// Check if resource matches pattern (may query lineage for provenance)
    fn matches_resource(
        &self,
        resource: &Resource,
        pattern: &ResourcePattern,
        lineage: &DataLineage,
        triplet: &AuthTriplet,
    ) -> bool {
        match pattern {
            ResourcePattern::Any => true,
            ResourcePattern::File { patterns } => match resource {
                Resource::File { path_pattern, .. } => {
                    // Check if the file path matches any of the glob patterns
                    self.matches_file_patterns(path_pattern, patterns)
                }
                _ => false,
            },
            ResourcePattern::Binding { name } => match resource {
                Resource::Binding { name: binding_name, .. } => {
                    if let Some(pattern_name) = name {
                        binding_name == pattern_name
                    } else {
                        true // Any binding
                    }
                }
                _ => false,
            },
            ResourcePattern::WithProvenance { file_patterns } => {
                // Query lineage to check if data came from matching files
                self.matches_provenance(resource, file_patterns, lineage, triplet)
            }
            ResourcePattern::AnyOf { patterns } => patterns
                .iter()
                .any(|p| self.matches_resource(resource, p, lineage, triplet)),
        }
    }

    /// Check if a file path matches any glob pattern
    fn matches_file_patterns(&self, path: &str, patterns: &[String]) -> bool {
        patterns.iter().any(|pattern_str| {
            if let Ok(pattern) = Pattern::new(pattern_str) {
                pattern.matches(path)
            } else {
                false
            }
        })
    }

    /// Check if resource's provenance includes files matching patterns
    fn matches_provenance(
        &self,
        resource: &Resource,
        file_patterns: &[String],
        lineage: &DataLineage,
        _triplet: &AuthTriplet,
    ) -> bool {
        // Get the node that produced this resource
        let source_node = match resource {
            Resource::Binding { from_node, .. } => *from_node,
            Resource::NodeOutput { node_id } => *node_id,
            Resource::File { .. } => return false, // Files don't have provenance tracking
        };

        // Query lineage for source files
        if let Some(provenance) = lineage.get_node_provenance(source_node) {
            // Check if any source file matches the patterns
            for source_file in &provenance.source_files {
                if self.matches_file_patterns(source_file, file_patterns) {
                    return true;
                }
            }
        }

        false
    }

    /// Evaluate condition expressions
    fn evaluate_conditions(
        &self,
        conditions: &[Condition],
        triplet: &AuthTriplet,
        lineage: &DataLineage,
    ) -> bool {
        // Empty conditions = always true
        if conditions.is_empty() {
            return true;
        }

        // All conditions must be true (implicit AND)
        conditions
            .iter()
            .all(|cond| self.evaluate_condition(cond, triplet, lineage))
    }

    /// Evaluate a single condition
    fn evaluate_condition(
        &self,
        condition: &Condition,
        triplet: &AuthTriplet,
        lineage: &DataLineage,
    ) -> bool {
        match condition {
            Condition::FileMatches { pattern } => {
                // Check if the action involves a command matching the pattern
                match &triplet.action {
                    Action::ReadFile { command } | Action::WriteFile { command } => {
                        if let Ok(glob_pattern) = Pattern::new(pattern) {
                            glob_pattern.matches(command)
                        } else {
                            // Fallback to substring match if not a valid glob
                            command.contains(pattern)
                        }
                    }
                    Action::ExecutePlugin { command, .. } => {
                        if let Ok(glob_pattern) = Pattern::new(pattern) {
                            glob_pattern.matches(command)
                        } else {
                            command.contains(pattern)
                        }
                    }
                    _ => false,
                }
            }
            Condition::ProvenanceIncludes { patterns } => {
                self.matches_provenance(&triplet.resource, patterns, lineage, triplet)
            }
            Condition::BindingNameMatches { pattern } => match &triplet.resource {
                Resource::Binding { name, .. } => {
                    if let Ok(glob_pattern) = Pattern::new(pattern) {
                        glob_pattern.matches(name)
                    } else {
                        name.contains(pattern)
                    }
                }
                _ => false,
            },
            Condition::And { conditions } => conditions
                .iter()
                .all(|c| self.evaluate_condition(c, triplet, lineage)),
            Condition::Or { conditions } => conditions
                .iter()
                .any(|c| self.evaluate_condition(c, triplet, lineage)),
            Condition::Not { condition } => {
                !self.evaluate_condition(condition, triplet, lineage)
            }
        }
    }
}
