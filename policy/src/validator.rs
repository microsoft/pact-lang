//! Policy validator - matches triplets against policies to detect violations.

use crate::policy_spec::{
    ActionPattern, Condition, Effect, Policy, PolicySpec, PrincipalPattern, ResourcePattern,
};
use crate::triplet::{Action, AuthTriplet, Principal};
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
    ) -> Result<(), Violation> {
        for policy in &self.spec.policies {
            let decision = self.evaluate_policy(triplet, policy);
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
        policy: &Policy,
    ) -> Decision {
        if !self.matches_principal(&triplet.principal, &policy.principal) {
            return Decision::NoMatch;
        }

        if !self.matches_action(&triplet.action, &policy.action) {
            return Decision::NoMatch;
        }

        if !self.matches_resource(&policy.resource) {
            return Decision::NoMatch;
        }

        if !self.evaluate_conditions(&policy.conditions, triplet) {
            return Decision::NoMatch;
        }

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
                (Action::ReadFile { .. }, "read_file") => true,
                (Action::WriteFile { .. }, "write_file") => true,
                (Action::ExecuteTool { .. }, "execute_tool") => true,
                (Action::InvokeAgent { .. }, "invoke_agent") => true,
                _ => false,
            },
            ActionPattern::ReadFile => matches!(action, Action::ReadFile { .. }),
            ActionPattern::WriteFile => matches!(action, Action::WriteFile { .. }),
            ActionPattern::InvokeAgent => matches!(action, Action::InvokeAgent { .. }),
            ActionPattern::ExecuteTool => matches!(action, Action::ExecuteTool { .. }),
            ActionPattern::AnyOf { patterns } => {
                patterns.iter().any(|p| self.matches_action(action, p))
            }
        }
    }

    /// Check if resource matches pattern
    fn matches_resource(&self, pattern: &ResourcePattern) -> bool {
        match pattern {
            ResourcePattern::Any => true,
            ResourcePattern::AnyOf { patterns } => patterns
                .iter()
                .any(|p| self.matches_resource(p)),
        }
    }

    /// Evaluate condition expressions
    fn evaluate_conditions(
        &self,
        conditions: &[Condition],
        triplet: &AuthTriplet,
    ) -> bool {
        if conditions.is_empty() {
            return true;
        }

        conditions
            .iter()
            .all(|cond| self.evaluate_condition(cond, triplet))
    }

    /// Evaluate a single condition
    fn evaluate_condition(
        &self,
        condition: &Condition,
        triplet: &AuthTriplet,
    ) -> bool {
        match condition {
            Condition::FileMatches { pattern } => {
                match &triplet.action {
                    Action::ReadFile { command } | Action::WriteFile { command } => {
                        if let Ok(glob_pattern) = Pattern::new(pattern) {
                            glob_pattern.matches(command)
                        } else {
                            command.contains(pattern)
                        }
                    }
                    Action::ExecuteTool { description } => {
                        if let Ok(glob_pattern) = Pattern::new(pattern) {
                            glob_pattern.matches(description)
                        } else {
                            description.contains(pattern)
                        }
                    }
                    _ => false,
                }
            }
            Condition::And { conditions } => conditions
                .iter()
                .all(|c| self.evaluate_condition(c, triplet)),
            Condition::Or { conditions } => conditions
                .iter()
                .any(|c| self.evaluate_condition(c, triplet)),
            Condition::Not { condition } => {
                !self.evaluate_condition(condition, triplet)
            }
        }
    }
}
