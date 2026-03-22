//! AST interpreter for HADL programs.
//!
//! Tree-walking evaluator over `syntax::Expr`.
//!
//! # Module structure
//! - `environment` — Unified variable state (values, schema types, provenance)
//! - `js` — JavaScript evaluation via Boa
//! - `interpolation` — String `{var}` substitution
//! - `lvalue` — Nested field/index assignment
//! - `provenance` — Tool call tracking
//! - `copilot` — Copilot SDK client
//! - `helpers` — Small pure utility functions

pub mod copilot;
pub mod environment;
pub mod helpers;
pub mod lvalue;
pub mod provenance;
pub mod interpolation;
mod js;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value as JsonValue;
use thiserror::Error;
use tokio::sync::mpsc;

use policy::{AuthTriplet, CedarValidator, Principal, Action, Resource};
use syntax::*;
use types::{RuntimeError, RuntimeEvent, Value};

pub use copilot::CopilotClient;
pub use helpers::json_to_type;
pub use types::RuntimeError as RtError;

use helpers::{as_bool, cmp_op, lvalue_err_to_interp};

// ---------------------------------------------------------------------------
// Input provider
// ---------------------------------------------------------------------------

/// Input provider trait for user interactions.
#[async_trait]
pub trait InputProvider: Send + Sync {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError>;
}

/// Simple stdin input provider for CLI usage.
pub struct StdinInput;

#[async_trait]
impl InputProvider for StdinInput {
    async fn prompt(&self, message: &str) -> Result<String, RuntimeError> {
        println!("{}", message);
        let mut input = String::new();
        std::io::stdin()
            .read_line(&mut input)
            .map_err(|e| RuntimeError::Input(e.to_string()))?;
        Ok(input.trim().to_string())
    }
}

// ---------------------------------------------------------------------------
// Interpreter
// ---------------------------------------------------------------------------

/// Runtime context passed to the interpreter.
pub struct InterpreterContext<I: InputProvider> {
    pub input_provider: Arc<I>,
    pub copilot_client: Option<Arc<CopilotClient>>,
    pub policy_validator: Option<Arc<CedarValidator>>,
    pub event_tx: Option<mpsc::UnboundedSender<RuntimeEvent>>,
}

/// The tree-walking AST interpreter.
pub struct Interpreter<I: InputProvider> {
    /// Unified variable environment (values, schema types, provenance).
    env: environment::Environment,
    /// Monotonic counter for unique call-site IDs.
    call_counter: usize,
    ctx: InterpreterContext<I>,
    /// Persistent JavaScript context for `js` expressions.
    js: js::JsRuntime,
    /// Maximum retries for self-healing schema errors (from @retries pragma).
    max_retries: usize,
    /// Set when a schema variable is mutated via Assign (triggers recheck).
    schema_dirty: bool,
}

impl<I: InputProvider> Interpreter<I> {
    pub fn new(ctx: InterpreterContext<I>) -> Self {
        Self {
            env: environment::Environment::new(),
            call_counter: 0,
            ctx,
            js: js::JsRuntime::new(),
            max_retries: 3,
            schema_dirty: false,
        }
    }

    fn emit(&self, event: RuntimeEvent) {
        if let Some(tx) = &self.ctx.event_tx {
            let _ = tx.send(event);
        }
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
            Expr::SizeLit { value, .. } => Ok(JsonValue::Number((*value).into())),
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

                let val = self.eval(value).await?;
                // Gradual schema typing: register concrete type if annotated as Schema
                // or if annotation refers to a Schema-typed variable (nested schemas)
                let is_schema_annotation = match ty {
                    Some(Type::Schema) => true,
                    Some(Type::Named(ident)) => self.env.has_schema_type(&ident.name),
                    _ => false,
                };
                let schema_type = if is_schema_annotation {
                    match serde_json::from_value::<types::SchemaType>(val.clone()) {
                        Ok(schema) => Some(syntax::schema_to_type(&schema)),
                        Err(_) => None, // Not a schema value — that's OK for non-Schema annotations
                    }
                } else {
                    None
                };
                // Bind the variable first (creates the entry in the environment)
                self.env.bind(name.name.clone(), val, *mutable);
                // Then set schema type and provenance (require var to exist)
                if let Some(concrete_type) = schema_type {
                    self.env.set_schema_type(&name.name, concrete_type);
                }
                if let Some(prov) = prov_entry {
                    self.env.set_provenance(&name.name, prov);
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

            // --- Field assignment (e.g. `r.name = "new"`) ---
            Expr::FieldAssign { base, field, value } => {
                let (root_name, segments) = lvalue::collect_lvalue_path(base)
                    .map_err(|e| InterpreterError::TypeMismatch(e.to_string()))?;
                let mut resolved = Vec::new();
                for seg in segments {
                    match seg {
                        lvalue::LvalueSegment::Field(name) => resolved.push(lvalue::ResolvedPathOp::Field(name)),
                        lvalue::LvalueSegment::Index(idx_expr) => {
                            let idx_val = self.eval(idx_expr).await?;
                            let i = idx_val.as_u64()
                                .ok_or_else(|| InterpreterError::TypeMismatch("index must be integer".into()))? as usize;
                            resolved.push(lvalue::ResolvedPathOp::Index(i));
                        }
                    }
                }
                resolved.push(lvalue::ResolvedPathOp::Field(field.name.clone()));
                let val = self.eval(value).await?;
                let (root_val, mutable) = self.env.get_mut(&root_name)
                    .ok_or_else(|| InterpreterError::UndefinedVariable(root_name.clone()))?;
                if !mutable {
                    return Err(InterpreterError::AssignToImmutable(root_name));
                }
                lvalue::set_nested(root_val, &resolved, val)
                    .map_err(lvalue_err_to_interp)?;
                Ok(JsonValue::Null)
            }

            // --- Index assignment (e.g. `arr[0] = 99`) ---
            Expr::IndexAssign { base, index, value } => {
                let (root_name, segments) = lvalue::collect_lvalue_path(base)
                    .map_err(|e| InterpreterError::TypeMismatch(e.to_string()))?;
                let mut resolved = Vec::new();
                for seg in segments {
                    match seg {
                        lvalue::LvalueSegment::Field(name) => resolved.push(lvalue::ResolvedPathOp::Field(name)),
                        lvalue::LvalueSegment::Index(idx_expr) => {
                            let idx_val = self.eval(idx_expr).await?;
                            let i = idx_val.as_u64()
                                .ok_or_else(|| InterpreterError::TypeMismatch("index must be integer".into()))? as usize;
                            resolved.push(lvalue::ResolvedPathOp::Index(i));
                        }
                    }
                }
                let idx_val = self.eval(index).await?;
                let i = idx_val.as_u64()
                    .ok_or_else(|| InterpreterError::TypeMismatch("index must be integer".into()))? as usize;
                resolved.push(lvalue::ResolvedPathOp::Index(i));
                let val = self.eval(value).await?;
                let (root_val, mutable) = self.env.get_mut(&root_name)
                    .ok_or_else(|| InterpreterError::UndefinedVariable(root_name.clone()))?;
                if !mutable {
                    return Err(InterpreterError::AssignToImmutable(root_name));
                }
                lvalue::set_nested(root_val, &resolved, val)
                    .map_err(lvalue_err_to_interp)?;
                Ok(JsonValue::Null)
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
                }
                Ok(result)
            }

            // --- Prompts ---
            Expr::User(prompt) => {
                let msg = self.eval_prompt(prompt).await?;
                self.emit(RuntimeEvent::UserPrompt(msg.clone()));
                let input = self.ctx.input_provider.prompt(&msg).await
                    .map_err(InterpreterError::Runtime)?;
                let val = JsonValue::String(input.clone());
                self.emit(RuntimeEvent::UserInput(Value::new(val.clone())));
                Ok(val)
            }
            Expr::Tool { prompt, principal } => {
                let desc = self.eval_prompt(prompt).await?;
                let name = principal.as_ref().map(|p| p.value.as_str()).unwrap_or("tool");
                self.check_policy(name, &desc)?;
                self.emit(RuntimeEvent::ToolExecuting(desc.clone()));
                let result = if let Some(client) = &self.ctx.copilot_client {
                    client.tool_call(&desc).await
                        .map_err(|e| InterpreterError::CopilotError(e.to_string()))?
                } else {
                    JsonValue::String(format!("[tool result for: {desc}]"))
                };
                self.emit(RuntimeEvent::ToolComplete(Value::new(result.clone())));
                Ok(result)
            }
            Expr::Agent { prompt, principal } => {
                let instruction = self.eval_prompt(prompt).await?;
                let name = principal.as_ref().map(|p| p.value.as_str()).unwrap_or("agent");
                self.check_policy(name, &instruction)?;
                self.emit(RuntimeEvent::ToolExecuting(instruction.clone()));
                let result = if let Some(client) = &self.ctx.copilot_client {
                    client.agent_call(&instruction).await
                        .map_err(|e| InterpreterError::CopilotError(e.to_string()))?
                } else {
                    JsonValue::String(format!("[agent result for: {instruction}]"))
                };
                self.emit(RuntimeEvent::ToolComplete(Value::new(result.clone())));
                Ok(result)
            }

            // --- JavaScript ---
            Expr::Js(js_expr) => {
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

            // --- Array ---
            Expr::Array(elems) => {
                let mut arr = Vec::new();
                for e in elems {
                    arr.push(self.eval(e).await?);
                }
                Ok(JsonValue::Array(arr))
            }

            // --- Record ---
            Expr::Record(fields) => {
                let mut map = serde_json::Map::new();
                for fi in fields {
                    let val = self.eval(&fi.value).await?;
                    map.insert(fi.name.name.clone(), val);
                }
                Ok(JsonValue::Object(map))
            }

            // --- Record update ---
            Expr::RecordUpdate { base, updates } => {
                let mut obj = self.eval(base).await?;
                let map = obj.as_object_mut()
                    .ok_or_else(|| InterpreterError::TypeMismatch("expected record".into()))?;
                for upd in updates {
                    let val = self.eval(&upd.value).await?;
                    map.insert(upd.name.name.clone(), val);
                }
                Ok(obj)
            }

            // --- Field access ---
            Expr::FieldAccess { base, field } => {
                let obj = self.eval(base).await?;
                obj.get(&field.name)
                    .cloned()
                    .ok_or_else(|| InterpreterError::FieldNotFound(field.name.clone()))
            }

            // --- Index ---
            Expr::Index { base, index } => {
                let arr = self.eval(base).await?;
                let idx = self.eval(index).await?;
                let i = idx.as_u64()
                    .ok_or_else(|| InterpreterError::TypeMismatch("index must be integer".into()))?;
                arr.get(i as usize)
                    .cloned()
                    .ok_or_else(|| InterpreterError::IndexOutOfBounds(i as usize))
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
    fn check_policy(&mut self, principal_name: &str, description: &str) -> Result<(), InterpreterError> {
        if let Some(validator) = &self.ctx.policy_validator {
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
                        .map_err(|e| InterpreterError::CopilotError(e.to_string()))?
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
                        StringPart::HadlExpr(expr) => {
                            let val = self.eval(expr).await?;
                            match &val {
                                JsonValue::String(s) => result.push_str(s),
                                other => result.push_str(&other.to_string()),
                            }
                        }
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

    #[error(transparent)]
    Runtime(#[from] RuntimeError),
}
