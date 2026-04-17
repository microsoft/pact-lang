//! AST interpreter for HADL programs.
//!
//! Tree-walking evaluator over `syntax::Expr`.
//!
//! # Module structure
//! - `comm` — UserComm trait for agent↔user communication
//! - `environment` — Unified variable state (values, schema types, provenance)
//! - `js` — JavaScript evaluation via Boa
//! - `interpolation` — String interpolation utilities
//! - `provenance` — Tool call tracking
//! - `copilot` — Copilot SDK client
//! - `helpers` — Small pure utility functions

pub mod comm;
pub mod copilot;
pub mod environment;
pub mod helpers;
pub mod provenance;
pub mod interpolation;
mod js;
use js::f64_to_json_number;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value as JsonValue;
use thiserror::Error;

use policy::{AuthTriplet, CedarValidator, Principal, Action, Resource};
use syntax::*;
use types::{RuntimeError, RuntimeEvent, Value};

pub use comm::{UserComm, StdinComm, TranscriptComm, TuiComm};
pub use copilot::CopilotClient;
pub use helpers::json_to_type;

use helpers::{as_bool, cmp_op};

// ---------------------------------------------------------------------------
// Interpreter
// ---------------------------------------------------------------------------

/// Runtime context passed to the interpreter.
pub struct InterpreterContext<C: UserComm> {
    pub comm: Arc<C>,
    pub copilot_client: Option<Arc<CopilotClient>>,
}

/// The tree-walking AST interpreter.
pub struct Interpreter<C: UserComm> {
    /// Unified variable environment (values, schema types, provenance).
    env: environment::Environment,
    /// Monotonic counter for unique call-site IDs.
    call_counter: usize,
    ctx: InterpreterContext<C>,
    /// Persistent JavaScript context for `js` expressions.
    js: js::JsRuntime,
    /// Maximum retries for self-healing schema errors (from @retries pragma).
    max_retries: usize,
    /// Set when a schema variable is mutated via Assign (triggers recheck).
    schema_dirty: bool,
    /// Cedar policy validator — mutable so gradual policies can update it.
    policy_validator: Option<CedarValidator>,
    /// When set, the next tool call will use this JSON schema via the SDK's
    /// `parameters_schema` instead of relying on prompt-embedded schemas.
    pending_tool_schema: Option<JsonValue>,
}

impl<C: UserComm> Interpreter<C> {
    pub fn new(ctx: InterpreterContext<C>, policy_validator: Option<CedarValidator>) -> Self {
        Self {
            env: environment::Environment::new(),
            call_counter: 0,
            ctx,
            js: js::JsRuntime::new(),
            max_retries: 3,
            schema_dirty: false,
            policy_validator,
            pending_tool_schema: None,
        }
    }

    fn emit(&self, event: RuntimeEvent) {
        self.ctx.comm.send("interpreter", event);
    }

    /// Emit an ExprStarted event for instruction pointer tracking.
    fn emit_expr_started(&self, prompt: &Prompt, kind: &str) {
        let span = match prompt {
            Prompt::Lit(lit) => lit.span,
        };
        self.emit(RuntimeEvent::ExprStarted {
            start: span.start,
            end: span.end,
            description: kind.to_string(),
        });
    }

    /// Run a full program: evaluate the first workflow.
    ///
    /// Arguments are bound to the workflow's parameters before evaluating the body.
    /// Pass an empty map for workflows with no parameters.
    pub async fn run(&mut self, program: &Program, args: &HashMap<String, JsonValue>) -> Result<JsonValue, InterpreterError> {
        // Extract pragmas
        for pragma in &program.pragmas {
            if let Pragma::Retries(n) = pragma {
                self.max_retries = *n as usize;
            }
        }

        // Collect type declarations for re-typechecking
        for decl in &program.declarations {
            if let Declaration::Type(td) = decl {
                self.env.declare_type(td.name.name.clone(), td.ty.clone());
            }
        }

        // Find the first (or only) workflow
        let wf = program.declarations.iter().find_map(|d| match d {
            Declaration::Workflow(w) => Some(w),
            _ => None,
        }).ok_or(InterpreterError::NoWorkflow)?;

        // Validate and bind workflow parameters
        for param in &wf.params {
            let value = args.get(&param.name.name).ok_or_else(|| {
                InterpreterError::MissingArgument(param.name.name.clone())
            })?;
            self.env.bind(param.name.name.clone(), value.clone(), false);
        }
        for key in args.keys() {
            if !wf.params.iter().any(|p| p.name.name == *key) {
                return Err(InterpreterError::UnknownArgument(key.clone()));
            }
        }

        self.emit(RuntimeEvent::Started);
        self.emit(RuntimeEvent::WorkflowEntered(wf.name.name.clone()));

        let result = self.eval(&wf.body).await?;

        self.emit(RuntimeEvent::Completed(Value::new(result.clone())));
        Ok(result)
    }

    /// Evaluate an expression, returning a JSON value.
    pub fn eval<'a>(&'a mut self, expr: &'a Expr) -> Pin<Box<dyn Future<Output = Result<JsonValue, InterpreterError>> + 'a>> {
        Box::pin(async move {
        match expr {
            // --- Literals ---
            Expr::StringLit(lit) => Ok(JsonValue::String(lit.value.clone())),
            Expr::NumberLit { value, .. } => Ok(f64_to_json_number(*value)),
            Expr::BoolLit { value, .. } => Ok(JsonValue::Bool(*value)),

            // --- Variable lookup ---
            Expr::Var(ident) => {
                self.env.get(&ident.name)
                    .map(|(v, _)| v.clone())
                    .ok_or_else(|| InterpreterError::UndefinedVariable(ident.name.clone()))
            }

            // --- Let / Var binding ---
            Expr::Let { name, ty, value, mutable } => {
                // Record provenance BEFORE binding (to get correct dependency tracking)
                let prov_entry = provenance::record(value, &self.env);

                // When the target type is Policy and the value is a tool call,
                // inject the PolicySpec JSON schema via the SDK so the LLM
                // knows the expected output structure without prompt-embedding.
                if matches!(ty, Some(Type::Policy)) {
                    if matches!(value.as_ref(), Expr::Tool { .. }) {
                        self.pending_tool_schema = Some(policy::PolicySpec::json_schema());
                    }
                }

                let val = self.eval(value).await?;
                self.pending_tool_schema = None;
                // Gradual schema typing: register concrete type if annotated as Schema
                // or if annotation refers to a Schema-typed variable (nested schemas)
                let is_schema_annotation = match ty {
                    Some(Type::Schema) => true,
                    Some(Type::Named(ident)) => self.env.has_schema_type(&ident.name),
                    _ => false,
                };

                // If the annotation references a schema variable, validate the value
                if let Some(Type::Named(ident)) = ty {
                    if self.env.get_schema_type(&ident.name).is_some() {
                        // Reconstruct SchemaType from stored Type for validation
                        // We need the original SchemaType — look it up from the JSON value
                        if let Some((schema_val, _)) = self.env.get(&ident.name) {
                            if let Ok(schema) = serde_json::from_value::<types::SchemaType>(schema_val.clone()) {
                                schema.validate(&types::Value::from(val.clone()))
                                    .map_err(|e| InterpreterError::SchemaTypeError(
                                        format!("value does not match schema `{}`: {}", ident.name, e)
                                    ))?;
                            }
                        }
                    }
                }

                let schema_type = if is_schema_annotation {
                    match serde_json::from_value::<types::SchemaType>(val.clone()) {
                        Ok(schema) => Some(syntax::schema_to_type(&schema)),
                        Err(_) => None, // Not a schema value — that's OK for non-Schema annotations
                    }
                } else {
                    None
                };
                // Gradual policy typing: detect Policy annotation
                let is_policy_annotation = matches!(ty, Some(Type::Policy));

                // Bind the variable first (creates the entry in the environment)
                self.env.bind(name.name.clone(), val, *mutable);
                // Then set schema type and provenance (require var to exist)
                if let Some(concrete_type) = schema_type {
                    self.env.set_schema_type(&name.name, concrete_type);
                }
                if let Some(prov) = prov_entry {
                    self.env.set_provenance(&name.name, prov);
                }
                // Mark as policy variable for gradual policy typing
                if is_policy_annotation {
                    self.env.set_is_policy(&name.name, true);
                }
                Ok(JsonValue::Null)
            }

            // --- Assignment ---
            Expr::Assign { target, value } => {
                let val = self.eval(value).await?;
                // Check if we're reassigning a Schema-typed variable
                let was_schema = self.env.has_schema_type(&target.name);
                match self.env.assign(&target.name, val.clone()) {
                    Ok(()) => {
                        // If target was Schema-typed, re-register the concrete type
                        if was_schema {
                            match serde_json::from_value::<types::SchemaType>(val) {
                                Ok(schema) => {
                                    let concrete = syntax::schema_to_type(&schema);
                                    self.env.set_schema_type(&target.name, concrete);
                                    self.schema_dirty = true;
                                }
                                Err(e) => {
                                    return Err(InterpreterError::SchemaTypeError(
                                        format!("failed to re-parse Schema for `{}`: {}", target.name, e)
                                    ));
                                }
                            }
                        }
                        Ok(JsonValue::Null)
                    }
                    Err((true, _)) => Err(InterpreterError::AssignToImmutable(target.name.clone())),
                    Err((false, _)) => Err(InterpreterError::UndefinedVariable(target.name.clone())),
                }
            }

            // --- Sequencing ---
            Expr::Seq(exprs) => {
                let mut result = JsonValue::Null;
                for (i, e) in exprs.iter().enumerate() {
                    result = self.eval(e).await?;

                    // Gradual schema typing: trigger recheck when schema types change.
                    let remaining = &exprs[i + 1..];
                    if remaining.is_empty() {
                        continue;
                    }

                    // Case 1: Schema-typed Let binding (initial registration)
                    if let Expr::Let { ty: Some(Type::Schema), name, .. } = e {
                        if self.env.has_schema_type(&name.name) {
                            // Best-effort recheck — don't fail if remaining code
                            // will mutate schemas (the dirty recheck handles that)
                            let _ = self.recheck_with_schemas(remaining);
                        }
                    }

                    // Case 2: Schema variable mutated (via Assign or inside control flow)
                    if self.schema_dirty {
                        self.schema_dirty = false;
                        if let Err(type_err) = self.recheck_with_schemas(remaining) {
                            // This is authoritative — the schema was just mutated
                            self.heal_schema_error("_", e, remaining, &type_err).await?;
                        }
                    }

                    // Case 3: Enforce expression → validate, compile, install policy
                    // (Policy-typed Let bindings no longer auto-install; the user
                    //  must explicitly call `enforce <var>` to activate a policy.)
                    if let Expr::Enforce { policy } = e {
                        if self.env.is_policy(&policy.name) {
                            if let Some((val, _)) = self.env.get(&policy.name) {
                                let val = val.clone();
                                let var_name = policy.name.clone();
                                self.enforce_gradual_policy(&var_name, val, remaining).await?;
                            }
                        }
                    }
                }
                Ok(result)
            }

            // --- Prompts ---
            Expr::Ask(prompt) => {
                self.emit_expr_started(prompt, "ask");
                let msg = self.eval_prompt(prompt).await?;
                self.emit(RuntimeEvent::UserPrompt(msg.clone()));
                let input = self.ctx.comm.recv().await
                    .map_err(InterpreterError::Runtime)?;
                let val = JsonValue::String(input.clone());
                self.emit(RuntimeEvent::UserInput(Value::new(val.clone())));
                Ok(val)
            }
            Expr::Say(prompt) => {
                self.emit_expr_started(prompt, "say");
                let msg = self.eval_prompt(prompt).await?;
                self.emit(RuntimeEvent::Say(msg));
                Ok(JsonValue::Null)
            }
            Expr::Tool { prompt, principal } => {
                self.emit_expr_started(prompt, "tool");
                let desc = self.eval_prompt(prompt).await?;
                let name = self.resolve_principal(principal, "tool")?;
                self.check_policy(&name, &desc)?;
                self.emit(RuntimeEvent::ToolExecuting(desc.clone()));
                let schema = self.pending_tool_schema.take();
                let result = if let Some(client) = &self.ctx.copilot_client {
                    if let Some(schema) = &schema {
                        client.tool_call_with_schema(&desc, schema).await
                            .map_err(InterpreterError::CopilotError)?
                    } else {
                        client.tool_call(&desc).await
                            .map_err(InterpreterError::CopilotError)?
                    }
                } else {
                    JsonValue::String(format!("[tool result for: {desc}]"))
                };
                self.emit(RuntimeEvent::ToolComplete(Value::new(result.clone())));
                Ok(result)
            }
            Expr::Agent { prompt, principal } => {
                self.emit_expr_started(prompt, "agent");
                let instruction = self.eval_prompt(prompt).await?;
                let name = self.resolve_principal(principal, "agent")?;
                self.check_policy(&name, &instruction)?;
                self.emit(RuntimeEvent::ToolExecuting(instruction.clone()));
                let result = if let Some(client) = &self.ctx.copilot_client {
                    client.agent_call(&instruction).await
                        .map_err(InterpreterError::CopilotError)?
                } else {
                    JsonValue::String(format!("[agent result for: {instruction}]"))
                };
                self.emit(RuntimeEvent::ToolComplete(Value::new(result.clone())));
                Ok(result)
            }

            // --- JavaScript ---
            Expr::Js(js_expr) => {
                self.emit(RuntimeEvent::ExprStarted {
                    start: js_expr.span.start,
                    end: js_expr.span.end,
                    description: "js".to_string(),
                });
                let code = interpolation::interpolate(&js_expr.code, &self.env);
                let mut env_map = self.env.to_var_map();
                let result = self.js.eval(&code, &env_map)
                    .map_err(InterpreterError::JsError)?;
                self.js.writeback_mutable(&mut env_map);
                for (name, (value, mutable)) in env_map {
                    if mutable {
                        self.env.bind(name, value, true);
                    }
                }
                Ok(result)
            }

            // --- Enforce: activate a policy variable (actual work done in Seq handler) ---
            Expr::Enforce { policy } => {
                // Verify the variable exists and is a policy
                if !self.env.is_policy(&policy.name) {
                    return Err(InterpreterError::TypeMismatch(
                        format!("`{}` is not a Policy variable", policy.name)
                    ));
                }
                // The actual installation happens in the Seq handler which has
                // access to the remaining expressions for scoped validation.
                // When evaluated standalone (not in a Seq), install immediately.
                if let Some((val, _)) = self.env.get(&policy.name) {
                    let val = val.clone();
                    let var_name = policy.name.clone();
                    self.enforce_gradual_policy(&var_name, val, &[]).await?;
                }
                Ok(JsonValue::Null)
            }

            // --- Eval: call a first-class workflow ---
            Expr::Eval { func, args } => {
                let wf_val = self.eval(func).await?;
                // Deserialize the JSON workflow AST into a Program
                let wf_program: syntax::Program = serde_json::from_value(wf_val.clone())
                    .map_err(|e| InterpreterError::TypeMismatch(
                        format!("failed to deserialize workflow: {e}")
                    ))?;
                // Find the workflow declaration
                let wf_decl = wf_program.declarations.iter().find_map(|d| match d {
                    Declaration::Workflow(w) => Some(w),
                    _ => None,
                }).ok_or_else(|| InterpreterError::TypeMismatch(
                    "workflow value contains no workflow declaration".into()
                ))?;
                // Evaluate args and bind to workflow params
                if args.len() != wf_decl.params.len() {
                    return Err(InterpreterError::TypeMismatch(format!(
                        "eval: expected {} args, got {}", wf_decl.params.len(), args.len()
                    )));
                }
                for (param, arg_expr) in wf_decl.params.iter().zip(args.iter()) {
                    let arg_val = self.eval(arg_expr).await?;
                    self.env.bind(param.name.name.clone(), arg_val, false);
                }
                // Evaluate the workflow body in current context (closure semantics)
                self.eval(&wf_decl.body).await
            }

            // --- If ---
            Expr::If { cond, then_body, else_body } => {
                let c = self.eval(cond).await?;
                if as_bool(&c)? {
                    self.eval(then_body).await
                } else if let Some(else_expr) = else_body {
                    self.eval(else_expr).await
                } else {
                    Ok(JsonValue::Null)
                }
            }

            // --- While ---
            Expr::While { cond, body } => {
                loop {
                    let c = self.eval(cond).await?;
                    if !as_bool(&c)? {
                        break;
                    }
                    self.eval(body).await?;
                }
                Ok(JsonValue::Null)
            }

            // --- For ---
            Expr::For { item, collection, body } => {
                let col = self.eval(collection).await?;
                let arr = col.as_array()
                    .ok_or_else(|| InterpreterError::TypeMismatch("expected array".into()))?;
                let mut results = Vec::new();
                for elem in arr.clone() {
                    self.env.bind(item.name.clone(), elem, false);
                    let r = self.eval(body).await?;
                    results.push(r);
                }
                Ok(JsonValue::Array(results))
            }

            // --- Comparisons ---
            Expr::Eq(l, r) => {
                let lv = self.eval(l).await?;
                let rv = self.eval(r).await?;
                Ok(JsonValue::Bool(lv == rv))
            }
            Expr::NotEq(l, r) => {
                let lv = self.eval(l).await?;
                let rv = self.eval(r).await?;
                Ok(JsonValue::Bool(lv != rv))
            }
            Expr::Lt(l, r) => cmp_op(self, l, r, |a, b| a < b).await,
            Expr::Le(l, r) => cmp_op(self, l, r, |a, b| a <= b).await,
            Expr::Gt(l, r) => cmp_op(self, l, r, |a, b| a > b).await,
            Expr::Ge(l, r) => cmp_op(self, l, r, |a, b| a >= b).await,
        }
        }) // Box::pin(async move { ... })
    }

    // -----------------------------------------------------------------------
    // Policy enforcement
    // -----------------------------------------------------------------------

    /// Check Cedar policy before executing a tool or agent call.
    /// No-op if no policy validator is configured.
    pub(crate) fn check_policy(&mut self, principal_name: &str, description: &str) -> Result<(), InterpreterError> {
        if let Some(validator) = &self.policy_validator {
            let call_id = self.call_counter;
            self.call_counter += 1;
            let principal = Principal::new(call_id, principal_name);
            let (action, resource) = if principal_name == "agent" || principal_name.ends_with("_agent") {
                (
                    Action::InvokeAgent { description: description.to_string() },
                    Resource::NodeOutput { node_id: call_id },
                )
            } else {
                (
                    Action::ExecuteTool { description: description.to_string() },
                    Resource::NodeOutput { node_id: call_id },
                )
            };
            let triplet = AuthTriplet::new(principal, action, resource);
            validator.validate_request(&triplet)
                .map_err(|(policy_id, reason)| {
                    let msg = format!("denied by policy {policy_id}: {reason}");
                    self.emit(RuntimeEvent::Error(msg.clone()));
                    InterpreterError::PolicyViolation(msg)
                })
        } else {
            Ok(())
        }
    }

    // -----------------------------------------------------------------------
    // Dynamic principal resolution
    // -----------------------------------------------------------------------

    /// Resolve a principal reference to a string name.
    /// Static `as "name"` returns the literal; dynamic `as var` looks up the variable.
    fn resolve_principal(&self, principal: &Option<PrincipalRef>, default: &str) -> Result<String, InterpreterError> {
        match principal {
            Some(PrincipalRef::Lit(lit)) => Ok(lit.value.clone()),
            Some(PrincipalRef::Var(ident)) => {
                match self.env.get(&ident.name) {
                    Some((JsonValue::String(s), _)) => Ok(s.clone()),
                    Some((other, _)) => Err(InterpreterError::TypeMismatch(
                        format!("principal `{}` must be String, got {}", ident.name, other)
                    )),
                    None => Err(InterpreterError::UndefinedVariable(ident.name.clone())),
                }
            }
            None => Ok(default.to_string()),
        }
    }

    // -----------------------------------------------------------------------
    // Gradual policy typing
    // -----------------------------------------------------------------------

    /// Enforce a gradual policy: install (with self-healing), then validate.
    ///
    /// This is the entry point called by the `enforce` expression. It performs:
    /// 1. Install the policy via `install_gradual_policy` (self-healing on errors)
    /// 2. Post-install validation: deny-all guard, action validation
    /// 3. Scoped principal validation — check `as` clauses until the next `enforce`
    ///
    /// Installation runs first so that deserialization failures trigger the
    /// self-healing retry loop (`@retries`) instead of failing immediately.
    pub(crate) async fn enforce_gradual_policy(
        &mut self,
        var_name: &str,
        val: JsonValue,
        remaining: &[Expr],
    ) -> Result<(), InterpreterError> {
        // 1. Pre-install validation (on normalized spec so LLM quirks are
        //    already fixed — avoids rejecting policies that normalize can repair).
        if let Ok(spec) = serde_json::from_value::<policy::PolicySpec>(val.clone()) {
            let normalized = spec.normalize();
            // Deny-all guard
            if let Some(policy_id) = normalized.has_deny_all() {
                return Err(InterpreterError::PolicyError(format!(
                    "policy '{}' is a blanket deny-all rule (forbid any/any/any with no conditions). \
                     This would block all subsequent operations in the workflow.",
                    policy_id
                )));
            }
        }

        // 2. Install the policy (with self-healing on deser/compilation errors)
        self.install_gradual_policy(var_name, val, remaining).await?;

        // 3. Post-install validation on the merged policy (runs after healing too)
        if let Some(validator) = &self.policy_validator {
            let spec = validator.spec();

            // Re-check deny-all on merged policy (in case healing produced one)
            if let Some(policy_id) = spec.has_deny_all() {
                return Err(InterpreterError::PolicyError(format!(
                    "policy '{}' is a blanket deny-all rule (forbid any/any/any with no conditions). \
                     This would block all subsequent operations in the workflow.",
                    policy_id
                )));
            }

            // Action validation skipped — normalize() already forced all actions
            // to Any, so validate_actions() would always pass.

            // Scoped principal validation — collect `as` clauses from remaining
            // expressions up to the next `enforce`, and verify they reference
            // principals defined in the now-active policy configuration.
            let defined = spec.defined_principals();
            // If the policy only uses `any` principals (no specific roles),
            // skip principal validation — any role is valid.
            if !defined.is_empty() {
                let scope = Self::exprs_until_next_enforce(remaining);
                let principal_refs = Self::collect_as_clauses(scope);
                let defined_list: Vec<&str> = defined.iter().map(|s| s.as_str()).collect();
                for pref in principal_refs {
                    match pref {
                        PrincipalRef::Lit(lit) => {
                            if !defined.contains(&lit.value) {
                                return Err(InterpreterError::PolicyError(format!(
                                    "principal '{}' is not defined in any active policy rule. \
                                     Known principals: [{}]",
                                    lit.value, defined_list.join(", ")
                                )));
                            }
                        }
                        PrincipalRef::Var(ident) => {
                            // Try to resolve the variable; skip if not yet assigned
                            if let Some((JsonValue::String(s), _)) = self.env.get(&ident.name) {
                                let s = s.clone();
                                if !defined.contains(&s) {
                                    return Err(InterpreterError::PolicyError(format!(
                                        "principal variable `{}` = '{}' is not defined in any active policy rule. \
                                         Known principals: [{}]",
                                        ident.name, s, defined_list.join(", ")
                                    )));
                                }
                            }
                            // Variable not yet assigned — skip, defer to runtime check_policy
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Get the slice of expressions from the start until the next `enforce`.
    fn exprs_until_next_enforce(exprs: &[Expr]) -> &[Expr] {
        for (i, e) in exprs.iter().enumerate() {
            if matches!(e, Expr::Enforce { .. }) {
                return &exprs[..i];
            }
            // Also check inside Seq nodes
            if let Expr::Seq(inner) = e {
                for sub in inner {
                    if matches!(sub, Expr::Enforce { .. }) {
                        return &exprs[..i];
                    }
                }
            }
        }
        exprs
    }

    /// Recursively collect all `as` clause PrincipalRefs from a slice of expressions.
    fn collect_as_clauses(exprs: &[Expr]) -> Vec<&PrincipalRef> {
        let mut refs = Vec::new();
        for expr in exprs {
            Self::collect_as_clauses_expr(expr, &mut refs);
        }
        refs
    }

    fn collect_as_clauses_expr<'a>(expr: &'a Expr, refs: &mut Vec<&'a PrincipalRef>) {
        match expr {
            Expr::Tool { principal: Some(p), .. } | Expr::Agent { principal: Some(p), .. } => {
                refs.push(p);
            }
            Expr::Seq(exprs) => {
                for e in exprs {
                    Self::collect_as_clauses_expr(e, refs);
                }
            }
            Expr::If { then_body, else_body, .. } => {
                Self::collect_as_clauses_expr(then_body, refs);
                if let Some(eb) = else_body {
                    Self::collect_as_clauses_expr(eb, refs);
                }
            }
            Expr::For { body, .. } => {
                Self::collect_as_clauses_expr(body, refs);
            }
            Expr::While { body, .. } => {
                Self::collect_as_clauses_expr(body, refs);
            }
            Expr::Let { value, .. } => {
                Self::collect_as_clauses_expr(value, refs);
            }
            _ => {}
        }
    }

    /// Validate, compile, and install a gradual policy.
    ///
    /// Merges with any existing policy (append-only — cannot remove existing rules).
    /// Cedar semantics ensure forbid always wins over permit.
    /// On compilation failure, triggers self-healing retry.
    pub(crate) async fn install_gradual_policy(
        &mut self,
        var_name: &str,
        val: JsonValue,
        remaining: &[Expr],
    ) -> Result<(), InterpreterError> {
        // 1. Deserialize and normalize (fix common LLM mistakes: wrong action
        //    types, glob patterns in file_matches, bare-string any_of patterns)
        let spec: policy::PolicySpec = match serde_json::from_value(val.clone()) {
            Ok(s) => s,
            Err(e) => {
                let err_msg = format!("invalid Policy JSON for `{}`: {}", var_name, e);
                return self.heal_policy_error(var_name, remaining, &err_msg).await;
            }
        };
        let spec = spec.normalize();

        // 2. Merge with existing (append-only)
        let merged_spec = if let Some(existing) = &self.policy_validator {
            let mut merged = existing.spec().policies.clone();
            merged.extend(spec.policies.clone());
            policy::PolicySpec {
                policies: merged,
                ..existing.spec().clone()
            }
        } else {
            spec.clone()
        };

        // 3. Compile Cedar policies
        match CedarValidator::new(merged_spec) {
            Ok(validator) => {
                self.policy_validator = Some(validator);
                self.emit(RuntimeEvent::PolicyInstalled(var_name.to_string()));
                Ok(())
            }
            Err(compile_err) => {
                // Cedar compilation failed — attempt self-healing
                self.heal_policy_error(var_name, remaining, &compile_err).await
            }
        }
    }

    // -----------------------------------------------------------------------
    // Self-healing policy errors
    // -----------------------------------------------------------------------

    /// Retry the tool call that produced a Policy value when Cedar compilation fails.
    async fn heal_policy_error(
        &mut self,
        policy_var: &str,
        _remaining: &[Expr],
        original_err: &str,
    ) -> Result<(), InterpreterError> {
        let max_retries = self.max_retries;

        let chain = self.env.causal_chain(policy_var);
        if chain.is_empty() {
            return Err(InterpreterError::PolicyError(original_err.to_string()));
        }

        for cause_var in &chain {
            let prov = match self.env.get_provenance(cause_var) {
                Some(p) => p.clone(),
                None => continue,
            };

            for attempt in 1..=max_retries {
                let retry_prompt = format!(
                    "{}\n\n[Policy Error - attempt {}/{}] The policy JSON failed to compile:\n{}\n\
                    Return ONLY valid JSON matching this exact schema:\n\
                    {{\"version\":\"1.0\",\"policies\":[{{\"id\":\"<name>\",\"effect\":\"permit|forbid\",\
                    \"principal\":{{\"type\":\"any\"}},\"action\":{{\"type\":\"any\"}},\"resource\":{{\"type\":\"any\"}},\
                    \"conditions\":[{{\"type\":\"file_matches\",\"pattern\":\"<glob>\"}}]}}],\
                    \"enforcement\":{{\"mode\":\"strict\",\"fail_fast\":true,\"default_effect\":\"forbid\"}}}}\n\
                    Valid principal types: any, role (with name field). \
                    Valid action types: any, execute_tool, read_file, write_file, invoke_agent. \
                    Valid resource types: any. All type fields are required and lowercase.",
                    prov.prompt, attempt, max_retries, original_err
                );

                self.emit(RuntimeEvent::ExprEvaluating(
                    format!("retrying `{}` (attempt {}/{})", cause_var, attempt, max_retries)
                ));

                let new_val = if let Some(client) = &self.ctx.copilot_client {
                    let (interpolated, _) = interpolation::interpolate_tracking(&retry_prompt, &self.env);
                    let schema = policy::PolicySpec::json_schema();
                    client.tool_call_with_schema(&interpolated, &schema).await
                        .map_err(InterpreterError::CopilotError)?
                } else {
                    // No real client — can't actually retry
                    return Err(InterpreterError::PolicyError(original_err.to_string()));
                };

                // Update the variable
                self.env.bind(cause_var.clone(), new_val.clone(), false);

                // Try compiling the policy directly (avoid recursive async)
                if let Ok(spec) = serde_json::from_value::<policy::PolicySpec>(new_val) {
                    let merged_spec = if let Some(existing) = &self.policy_validator {
                        let mut merged = existing.spec().policies.clone();
                        merged.extend(spec.policies);
                        policy::PolicySpec { policies: merged, ..existing.spec().clone() }
                    } else {
                        spec
                    };
                    if let Ok(validator) = CedarValidator::new(merged_spec) {
                        self.policy_validator = Some(validator);
                        self.emit(RuntimeEvent::PolicyInstalled(policy_var.to_string()));
                        return Ok(());
                    }
                }
            }
        }

        Err(InterpreterError::PolicyError(format!(
            "policy compilation failed after {} retries: {}", max_retries, original_err
        )))
    }

    // -----------------------------------------------------------------------
    // Gradual schema typing
    // -----------------------------------------------------------------------

    /// Re-typecheck remaining expressions after a Schema value has been resolved.
    ///
    /// Builds a TypeEnv from the current interpreter state (with schema variables
    /// mapped to their concrete record types) and checks the remaining expressions.
    fn recheck_with_schemas(&self, remaining: &[Expr]) -> Result<(), InterpreterError> {
        let env = self.env.to_type_env();

        // Type-check the remaining expressions
        let remaining_expr = if remaining.len() == 1 {
            remaining[0].clone()
        } else {
            Expr::Seq(remaining.to_vec())
        };

        // We don't know the expected return type here, so we just infer
        if let Err(err) = syntax::infer_expr(&mut env.clone(), &remaining_expr) {
            return Err(InterpreterError::SchemaTypeError(err.to_string()));
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Self-healing schema errors
    // -----------------------------------------------------------------------

    /// Attempt to heal a schema type error by retrying causal tool calls
    /// with the type error attached as feedback.
    ///
    /// Tries each tool call in the causal chain (most proximate first),
    /// up to MAX_SCHEMA_RETRIES attempts per variable.
    async fn heal_schema_error(
        &mut self,
        schema_var: &str,
        _schema_expr: &Expr,
        remaining: &[Expr],
        original_err: &InterpreterError,
    ) -> Result<(), InterpreterError> {
        let max_retries = self.max_retries;
        let err_msg = original_err.to_string();

        // Get the causal chain of tool calls that contributed to this schema
        let chain = self.env.causal_chain(schema_var);
        if chain.is_empty() {
            return Err(InterpreterError::SchemaTypeError(err_msg));
        }

        // Try healing each variable in the causal chain
        for cause_var in &chain {
            let prov = match self.env.get_provenance(cause_var) {
                Some(p) => p.clone(),
                None => continue,
            };

            for attempt in 1..=max_retries {
                // Build retry prompt with error feedback
                let retry_prompt = format!(
                    "{}\n\n[Type Error - attempt {}/{}] The previous result caused a type error:\n{}\nPlease fix the output to resolve this error.",
                    prov.prompt, attempt, max_retries, err_msg
                );

                self.emit(RuntimeEvent::ExprEvaluating(
                    format!("retrying `{}` (attempt {}/{})", cause_var, attempt, max_retries)
                ));

                // Re-invoke the tool call
                let new_val = if let Some(client) = &self.ctx.copilot_client {
                    let (interpolated, _) = interpolation::interpolate_tracking(&retry_prompt, &self.env);
                    client.tool_call(&interpolated).await
                        .map_err(InterpreterError::CopilotError)?
                } else {
                    // No real client — can't actually retry
                    return Err(InterpreterError::SchemaTypeError(err_msg));
                };

                // Update the variable
                self.env.bind(cause_var.clone(), new_val.clone(), false);

                // If this is the schema variable itself, re-parse the schema
                if cause_var == schema_var {
                    match serde_json::from_value::<types::SchemaType>(new_val) {
                        Ok(schema) => {
                            let concrete_type = syntax::schema_to_type(&schema);
                            self.env.set_schema_type(schema_var, concrete_type);
                        }
                        Err(_) => continue, // Schema still invalid, retry
                    }
                }

                // Re-typecheck
                if self.recheck_with_schemas(remaining).is_ok() {
                    return Ok(()); // Healed!
                }
            }
        }

        // All retries exhausted
        Err(InterpreterError::SchemaTypeError(format!(
            "schema type error after {} retries: {}", max_retries, err_msg
        )))
    }

    // -----------------------------------------------------------------------
    // String interpolation
    // -----------------------------------------------------------------------

    /// Evaluate a prompt's string parts, producing the interpolated string.
    /// Handles {hadl_expr} and `js_expr` interpolation.
    async fn eval_prompt(&mut self, prompt: &Prompt) -> Result<String, InterpreterError> {
        match prompt {
            Prompt::Lit(lit) => {
                if lit.parts.is_empty() {
                    // No interpolation parts — use the raw value
                    return Ok(lit.value.clone());
                }
                let mut result = String::new();
                for part in &lit.parts {
                    match part {
                        StringPart::Literal(s) => result.push_str(s),
                        StringPart::JsExpr(code) => {
                            let env_map = self.env.to_var_map();
                            let val = self.js.eval(code, &env_map)
                                .map_err(InterpreterError::JsError)?;
                            match &val {
                                JsonValue::String(s) => result.push_str(s),
                                other => result.push_str(&other.to_string()),
                            }
                        }
                    }
                }
                Ok(result)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum InterpreterError {
    #[error("no workflow found in program")]
    NoWorkflow,

    #[error("undefined variable: {0}")]
    UndefinedVariable(String),

    #[error("cannot assign to immutable variable: {0}")]
    AssignToImmutable(String),

    #[error("type mismatch: {0}")]
    TypeMismatch(String),

    #[error("field not found: {0}")]
    FieldNotFound(String),

    #[error("index out of bounds: {0}")]
    IndexOutOfBounds(usize),

    #[error("not yet implemented: {0}")]
    NotImplemented(String),

    #[error("policy violation: {0}")]
    PolicyViolation(String),

    #[error("copilot SDK error: {0}")]
    CopilotError(String),

    #[error("JavaScript error: {0}")]
    JsError(String),

    #[error("missing workflow argument: {0}")]
    MissingArgument(String),

    #[error("unknown workflow argument: {0}")]
    UnknownArgument(String),

    #[error("schema type error: {0}")]
    SchemaTypeError(String),

    #[error("policy error: {0}")]
    PolicyError(String),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),
}
