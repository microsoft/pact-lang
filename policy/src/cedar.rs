//! Cedar policy engine integration for runtime authorization.
//!
//! Converts HADL authorization triplets to Cedar requests and evaluates them
//! against compiled Cedar policies on a per-request basis at runtime.

use crate::policy_spec::{
    ActionPattern, Condition, Effect, Policy, PolicySpec, PrincipalPattern, ResourcePattern,
};
use crate::triplet::{Action, AuthTriplet, Resource};
use cedar_policy::{Authorizer, Context, Entities, EntityUid, PolicySet, Request};
use std::str::FromStr;

/// Cedar-based policy validator using Amazon's Cedar engine for runtime authorization.
pub struct CedarValidator {
    policy_set: PolicySet,
    spec: PolicySpec,
}

impl CedarValidator {
    /// Get a reference to the underlying policy specification.
    pub fn spec(&self) -> &PolicySpec {
        &self.spec
    }

    /// Create a new Cedar validator from a policy specification.
    ///
    /// Automatically injects a permit-all-default policy (effect permit,
    /// principal/action/resource all type any) so that everything is allowed
    /// unless explicitly forbidden by other rules.
    pub fn new(spec: PolicySpec) -> Result<Self, String> {
        let spec = Self::ensure_permit_all_default(spec);
        let policy_set = Self::spec_to_cedar(&spec)?;
        Ok(Self { policy_set, spec })
    }

    /// Ensure the spec contains a permit-all-default policy.
    /// If one already exists (a permit with principal=any, action=any, resource=any,
    /// no conditions), it is left in place; otherwise one is prepended.
    fn ensure_permit_all_default(mut spec: PolicySpec) -> PolicySpec {
        let has_permit_all = spec.policies.iter().any(|p| {
            p.effect == Effect::Permit
                && matches!(p.principal, PrincipalPattern::Any)
                && matches!(p.action, ActionPattern::Any)
                && matches!(p.resource, ResourcePattern::Any)
                && p.conditions.is_empty()
        });
        if !has_permit_all {
            spec.policies.insert(0, Policy {
                id: "permit-all-default".to_string(),
                description: "Baseline permit — everything allowed unless explicitly forbidden".to_string(),
                effect: Effect::Permit,
                principal: PrincipalPattern::Any,
                action: ActionPattern::Any,
                resource: ResourcePattern::Any,
                conditions: vec![],
            });
        }
        spec
    }

    /// Create a filtered validator scoped to specific policy IDs.
    ///
    /// Keeps all `permit` policies (baseline) and only the specified `forbid` policies.
    /// If a requested policy ID doesn't exist, it is silently ignored.
    pub fn filtered(&self, policy_ids: &[String]) -> Result<Self, String> {
        let filtered: Vec<Policy> = self.spec.policies.iter()
            .filter(|p| p.effect == Effect::Permit || policy_ids.contains(&p.id))
            .cloned()
            .collect();
        let spec = PolicySpec { policies: filtered, ..self.spec.clone() };
        Self::new(spec)
    }

    /// Get the compiled Cedar policy text for debugging/logging.
    pub fn cedar_policy_text(&self) -> Result<String, String> {
        let mut cedar_policies = Vec::new();
        for policy in &self.spec.policies {
            cedar_policies.push(Self::policy_to_cedar(policy)?);
        }
        Ok(cedar_policies.join("\n\n"))
    }

    /// Validate a single authorization triplet at runtime.
    ///
    /// Returns `Ok(())` if the action is allowed, or `Err((policy_id, reason))`
    /// if a policy forbids it.
    pub fn validate_request(
        &self,
        triplet: &AuthTriplet,
    ) -> Result<(), (String, String)> {
        // Build Cedar entities for this single triplet
        let entities = self.build_entities_for_triplet(triplet);

        // Convert triplet to Cedar request
        let request = self.triplet_to_request(triplet);

        // Ask Cedar for decision
        let response = Authorizer::new().is_authorized(&request, &self.policy_set, &entities);

        if let cedar_policy::Decision::Deny = response.decision() {
            for policy_id in response.diagnostics().reason() {
                return Err((
                    policy_id.to_string(),
                    format!("Cedar policy '{}' forbids this action", policy_id),
                ));
            }
            // Denied but no reason given — use default deny message
            return Err((
                "unknown".to_string(),
                "Cedar denied this action (no specific policy ID)".to_string(),
            ));
        }

        Ok(())
    }

    // ─── Cedar Policy Generation ───────────────────────────────────────

    /// Convert HADL PolicySpec to Cedar PolicySet.
    fn spec_to_cedar(spec: &PolicySpec) -> Result<PolicySet, String> {
        let mut cedar_policies = Vec::new();
        for policy in &spec.policies {
            cedar_policies.push(Self::policy_to_cedar(policy)?);
        }
        let policy_text = cedar_policies.join("\n\n");
        PolicySet::from_str(&policy_text).map_err(|e| {
            format!(
                "Failed to parse Cedar policies: {}\n\nGenerated policies:\n{}",
                e, policy_text
            )
        })
    }

    /// Convert a single HADL Policy to Cedar syntax string.
    fn policy_to_cedar(policy: &Policy) -> Result<String, String> {
        let effect = match policy.effect {
            Effect::Permit => "permit",
            Effect::Forbid => "forbid",
        };

        let principal = Self::principal_to_cedar(&policy.principal);
        let action = Self::action_to_cedar(&policy.action);
        let resource = Self::resource_to_cedar(&policy.resource);

        // Build when clauses
        let mut when_conditions = Vec::new();

        // Principal attribute checks
        match &policy.principal {
            PrincipalPattern::Role { name } => {
                when_conditions
                    .push(format!("  principal.node_type == \"{}\"", name));
            }
            PrincipalPattern::AnyOf { patterns } => {
                let checks: Vec<String> = patterns
                    .iter()
                    .filter_map(|p| match p {
                        PrincipalPattern::Role { name } => {
                            Some(format!("principal.node_type == \"{}\"", name))
                        }
                        _ => None,
                    })
                    .collect();
                if !checks.is_empty() {
                    when_conditions.push(format!("  ({})", checks.join(" || ")));
                }
            }
            _ => {}
        }

        // Action AnyOf checks
        if let ActionPattern::AnyOf { patterns } = &policy.action {
            let checks: Vec<String> = patterns
                .iter()
                .filter_map(|p| match p {
                    ActionPattern::ReadFile => {
                        Some("action == HADL::Action::\"ReadFile\"".to_string())
                    }
                    ActionPattern::WriteFile => {
                        Some("action == HADL::Action::\"WriteFile\"".to_string())
                    }
                    ActionPattern::InvokeAgent => {
                        Some("action == HADL::Action::\"InvokeAgent\"".to_string())
                    }
                    ActionPattern::ExecuteTool => {
                        Some("action == HADL::Action::\"ExecuteTool\"".to_string())
                    }
                    ActionPattern::ActionType { action } => {
                        Some(format!("action == HADL::Action::\"{}\"", action))
                    }
                    _ => None,
                })
                .collect();
            if !checks.is_empty() {
                when_conditions.push(format!("  ({})", checks.join(" || ")));
            }
        }

        // Conditions
        if !policy.conditions.is_empty() {
            let exprs: Vec<String> = policy
                .conditions
                .iter()
                .map(|c| Self::condition_to_cedar(c))
                .collect();
            let combined = if exprs.len() == 1 {
                exprs[0].clone()
            } else {
                format!("({})", exprs.join(" && "))
            };
            when_conditions.push(format!("  {}", combined));
        }

        let when_clause = if !when_conditions.is_empty() {
            format!("\nwhen {{\n{}\n}}", when_conditions.join(" &&\n"))
        } else {
            String::new()
        };

        Ok(format!(
            "@id(\"{}\")\n{}(\n  principal {},\n  action {},\n  resource {}\n){};",
            policy.id, effect, principal, action, resource, when_clause
        ))
    }

    /// Recursively convert a Condition to a Cedar expression.
    fn condition_to_cedar(condition: &Condition) -> String {
        match condition {
            Condition::FileMatches { pattern } => {
                format!(
                    "resource has command && resource.command like \"*{}*\"",
                    pattern
                )
            }
            Condition::Or { conditions } => {
                let exprs: Vec<String> =
                    conditions.iter().map(|c| Self::condition_to_cedar(c)).collect();
                if exprs.is_empty() {
                    "false".to_string()
                } else if exprs.len() == 1 {
                    exprs[0].clone()
                } else {
                    format!("({})", exprs.join(" || "))
                }
            }
            Condition::And { conditions } => {
                let exprs: Vec<String> =
                    conditions.iter().map(|c| Self::condition_to_cedar(c)).collect();
                if exprs.is_empty() {
                    "true".to_string()
                } else if exprs.len() == 1 {
                    exprs[0].clone()
                } else {
                    format!("({})", exprs.join(" && "))
                }
            }
            Condition::Not { condition } => {
                format!("!({})", Self::condition_to_cedar(condition))
            }
        }
    }

    fn principal_to_cedar(pattern: &PrincipalPattern) -> String {
        match pattern {
            PrincipalPattern::Any => "".to_string(),
            PrincipalPattern::Role { .. } => "is HADL::Node".to_string(),
            PrincipalPattern::AnyOf { .. } => "is HADL::Node".to_string(),
        }
    }

    fn action_to_cedar(pattern: &ActionPattern) -> String {
        match pattern {
            ActionPattern::Any => "".to_string(),
            ActionPattern::ReadFile => "== HADL::Action::\"ReadFile\"".to_string(),
            ActionPattern::WriteFile => "== HADL::Action::\"WriteFile\"".to_string(),
            ActionPattern::InvokeAgent => "== HADL::Action::\"InvokeAgent\"".to_string(),
            ActionPattern::ExecuteTool => "== HADL::Action::\"ExecuteTool\"".to_string(),
            ActionPattern::ActionType { action } => {
                format!("== HADL::Action::\"{}\"", action)
            }
            ActionPattern::AnyOf { .. } => "".to_string(),
        }
    }

    fn resource_to_cedar(pattern: &ResourcePattern) -> String {
        match pattern {
            ResourcePattern::Any => "".to_string(),
            ResourcePattern::AnyOf { .. } => "".to_string(),
        }
    }

    // ─── Entity Building ───────────────────────────────────────────────

    /// Build Cedar entities for a single triplet (runtime-focused).
    fn build_entities_for_triplet(
        &self,
        triplet: &AuthTriplet,
    ) -> Entities {
        let mut entities_json = Vec::new();

        // Principal entity (the node performing the action)
        let node_id = triplet.principal.node_id;

        let principal_attrs = serde_json::json!({
            "node_type": triplet.principal.node_type,
        });

        entities_json.push(serde_json::json!({
            "uid": { "type": "HADL::Node", "id": format!("node_{}", node_id) },
            "attrs": principal_attrs,
            "parents": []
        }));

        // Resource entity (only NodeOutput remains)
        let Resource::NodeOutput { node_id } = &triplet.resource;
        let mut attrs = serde_json::json!({ "node_id": node_id });

        if let Action::ExecuteTool { description } = &triplet.action {
            attrs["command"] = serde_json::Value::String(description.clone());
        }

        let resource_json = serde_json::json!({
            "uid": { "type": "HADL::Resource::Output", "id": format!("output_{}", node_id) },
            "attrs": attrs,
            "parents": []
        });
        entities_json.push(resource_json);

        Entities::from_json_value(serde_json::Value::Array(entities_json), None)
            .expect("Failed to create Cedar entities")
    }

    /// Convert an AuthTriplet to a Cedar authorization request.
    fn triplet_to_request(&self, triplet: &AuthTriplet) -> Request {
        let principal = EntityUid::from_str(&format!(
            "HADL::Node::\"node_{}\"",
            triplet.principal.node_id
        ))
        .expect("Invalid principal UID");

        let action_name = match &triplet.action {
            Action::ExecuteTool { .. } => "ExecuteTool",
            Action::ReadFile { .. } => "ReadFile",
            Action::WriteFile { .. } => "WriteFile",
            Action::InvokeAgent { .. } => "InvokeAgent",
        };
        let action = EntityUid::from_str(&format!("HADL::Action::\"{}\"", action_name))
            .expect("Invalid action UID");

        let Resource::NodeOutput { node_id } = &triplet.resource;
        let resource = EntityUid::from_str(&format!(
            "HADL::Resource::Output::\"output_{}\"",
            node_id
        ))
        .expect("Invalid resource UID");

        Request::new(principal, action, resource, Context::empty(), None)
            .expect("Failed to create Cedar request")
    }
}
