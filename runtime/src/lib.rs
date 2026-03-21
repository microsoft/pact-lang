//! AST interpreter for HADL programs.
//!
//! Tree-walking evaluator over `syntax::Expr`.

pub mod copilot;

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
pub use types::RuntimeError as RtError;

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

pub struct Interpreter<I: InputProvider> {
    /// Variable environment: name → (value, mutable?)
    env: HashMap<String, (JsonValue, bool)>,
    /// Monotonic counter for unique call-site IDs.
    call_counter: usize,
    ctx: InterpreterContext<I>,
    /// Persistent JavaScript context for `js` expressions.
    js_context: boa_engine::Context,
    /// Schema types resolved at runtime (gradual typing).
    /// Maps schema variable names to their concrete Type.
    schema_types: HashMap<String, Type>,
    /// Type declarations from the program (for re-typechecking).
    type_declarations: HashMap<String, Type>,
    /// Tool call provenance: variable name → how it was produced.
    provenance: HashMap<String, ToolProvenance>,
    /// Maximum retries for self-healing schema errors (from @retries pragma).
    max_retries: usize,
}

impl<I: InputProvider> Interpreter<I> {
    pub fn new(ctx: InterpreterContext<I>) -> Self {
        Self {
            env: HashMap::new(),
            call_counter: 0,
            ctx,
            js_context: boa_engine::Context::default(),
            schema_types: HashMap::new(),
            type_declarations: HashMap::new(),
            provenance: HashMap::new(),
            max_retries: 3,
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
                self.type_declarations.insert(td.name.name.clone(), td.ty.clone());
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
            self.env.insert(param.name.name.clone(), (value.clone(), false));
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
                // Record provenance if value is a tool/agent call
                self.record_provenance(&name.name, value);

                let val = self.eval(value).await?;
                // Gradual schema typing: if annotated as Schema, register the concrete type
                if matches!(ty, Some(Type::Schema)) {
                    match serde_json::from_value::<types::SchemaType>(val.clone()) {
                        Ok(schema) => {
                            let concrete_type = typecheck::schema_to_type(&schema);
                            self.schema_types.insert(name.name.clone(), concrete_type);
                        }
                        Err(e) => {
                            return Err(InterpreterError::SchemaTypeError(
                                format!("failed to parse Schema value for `{}`: {}", name.name, e)
                            ));
                        }
                    }
                }
                self.env.insert(name.name.clone(), (val, *mutable));
                Ok(JsonValue::Null)
            }

            // --- Assignment ---
            Expr::Assign { target, value } => {
                let val = self.eval(value).await?;
                match self.env.get(&target.name) {
                    Some((_, true)) => {
                        self.env.insert(target.name.clone(), (val, true));
                        Ok(JsonValue::Null)
                    }
                    Some((_, false)) => Err(InterpreterError::AssignToImmutable(target.name.clone())),
                    None => Err(InterpreterError::UndefinedVariable(target.name.clone())),
                }
            }

            // --- Field assignment (e.g. `r.name = "new"`) ---
            Expr::FieldAssign { base, field, value } => {
                let (root_name, segments) = collect_lvalue_path(base)?;
                let mut resolved = Vec::new();
                for seg in segments {
                    match seg {
                        LvalueSegment::Field(name) => resolved.push(ResolvedPathOp::Field(name)),
                        LvalueSegment::Index(idx_expr) => {
                            let idx_val = self.eval(idx_expr).await?;
                            let i = idx_val.as_u64()
                                .ok_or_else(|| InterpreterError::TypeMismatch("index must be integer".into()))? as usize;
                            resolved.push(ResolvedPathOp::Index(i));
                        }
                    }
                }
                resolved.push(ResolvedPathOp::Field(field.name.clone()));
                let val = self.eval(value).await?;
                let (root_val, mutable) = self.env.get_mut(&root_name)
                    .ok_or_else(|| InterpreterError::UndefinedVariable(root_name.clone()))?;
                if !*mutable {
                    return Err(InterpreterError::AssignToImmutable(root_name));
                }
                set_nested(root_val, &resolved, val)?;
                Ok(JsonValue::Null)
            }

            // --- Index assignment (e.g. `arr[0] = 99`) ---
            Expr::IndexAssign { base, index, value } => {
                let (root_name, segments) = collect_lvalue_path(base)?;
                let mut resolved = Vec::new();
                for seg in segments {
                    match seg {
                        LvalueSegment::Field(name) => resolved.push(ResolvedPathOp::Field(name)),
                        LvalueSegment::Index(idx_expr) => {
                            let idx_val = self.eval(idx_expr).await?;
                            let i = idx_val.as_u64()
                                .ok_or_else(|| InterpreterError::TypeMismatch("index must be integer".into()))? as usize;
                            resolved.push(ResolvedPathOp::Index(i));
                        }
                    }
                }
                let idx_val = self.eval(index).await?;
                let i = idx_val.as_u64()
                    .ok_or_else(|| InterpreterError::TypeMismatch("index must be integer".into()))? as usize;
                resolved.push(ResolvedPathOp::Index(i));
                let val = self.eval(value).await?;
                let (root_val, mutable) = self.env.get_mut(&root_name)
                    .ok_or_else(|| InterpreterError::UndefinedVariable(root_name.clone()))?;
                if !*mutable {
                    return Err(InterpreterError::AssignToImmutable(root_name));
                }
                set_nested(root_val, &resolved, val)?;
                Ok(JsonValue::Null)
            }

            // --- Sequencing ---
            Expr::Seq(exprs) => {
                let mut result = JsonValue::Null;
                for (i, e) in exprs.iter().enumerate() {
                    result = self.eval(e).await?;
                    // Gradual schema typing: after a Schema-typed let binding,
                    // re-typecheck the remaining expressions with concrete types.
                    // If re-typecheck fails, retry causal tool calls with error feedback.
                    if let Expr::Let { ty: Some(Type::Schema), name, .. } = e {
                        if self.schema_types.contains_key(&name.name) {
                            let remaining = &exprs[i + 1..];
                            if !remaining.is_empty() {
                                if let Err(type_err) = self.recheck_with_schemas(remaining) {
                                    self.heal_schema_error(&name.name, e, remaining, &type_err).await?;
                                }
                            }
                        }
                    }
                }
                Ok(result)
            }

            // --- Prompts ---
            Expr::User(prompt) => {
                let msg = self.interpolate_prompt(prompt);
                self.emit(RuntimeEvent::UserPrompt(msg.clone()));
                let input = self.ctx.input_provider.prompt(&msg).await
                    .map_err(InterpreterError::Runtime)?;
                let val = JsonValue::String(input.clone());
                self.emit(RuntimeEvent::UserInput(Value::new(val.clone())));
                Ok(val)
            }
            Expr::Tool { prompt, principal } => {
                let desc = self.interpolate_prompt(prompt);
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
                let instruction = self.interpolate_prompt(prompt);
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
                let code = self.interpolate_str(&js_expr.code);
                self.eval_js(&code)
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
                    self.env.insert(item.name.clone(), (elem, false));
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
        let mut env = typecheck::TypeEnv::new();

        // Bind all current variables into the type environment
        for (name, (value, mutable)) in &self.env {
            let ty = if self.schema_types.contains_key(name) {
                // This variable holds a Schema value — keep it as Type::Schema
                // so it can be used as a type annotation (gradual typing)
                Type::Schema
            } else {
                json_to_type(value)
            };
            env.bind(name, ty, *mutable);
        }

        // Also register resolved schema types as type declarations
        // so `let val: schema_var = ...` resolves the named type
        for (name, concrete_ty) in &self.schema_types {
            env.declare_type(name, concrete_ty.clone());
        }

        // Include program type declarations (type Foo = { ... })
        for (name, ty) in &self.type_declarations {
            env.declare_type(name, ty.clone());
        }

        // Type-check the remaining expressions
        let remaining_expr = if remaining.len() == 1 {
            remaining[0].clone()
        } else {
            Expr::Seq(remaining.to_vec())
        };

        // We don't know the expected return type here, so we just infer
        if let Err(err) = typecheck::infer_expr(&mut env, &remaining_expr) {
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
        let chain = self.causal_chain(schema_var);
        if chain.is_empty() {
            return Err(InterpreterError::SchemaTypeError(err_msg));
        }

        // Try healing each variable in the causal chain
        for cause_var in &chain {
            let prov = match self.provenance.get(cause_var) {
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
                    let (interpolated, _) = self.interpolate_str_tracking(&retry_prompt);
                    client.tool_call(&interpolated).await
                        .map_err(|e| InterpreterError::CopilotError(e.to_string()))?
                } else {
                    // No real client — can't actually retry
                    return Err(InterpreterError::SchemaTypeError(err_msg));
                };

                // Update the variable
                self.env.insert(cause_var.clone(), (new_val.clone(), false));

                // If this is the schema variable itself, re-parse the schema
                if cause_var == schema_var {
                    match serde_json::from_value::<types::SchemaType>(new_val) {
                        Ok(schema) => {
                            let concrete_type = typecheck::schema_to_type(&schema);
                            self.schema_types.insert(schema_var.to_string(), concrete_type);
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
    // Provenance tracking
    // -----------------------------------------------------------------------

    /// Record provenance when a tool/agent call result is bound to a variable.
    fn record_provenance(&mut self, var_name: &str, value_expr: &Expr) {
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
            let (_, deps) = self.interpolate_str_tracking(raw);
            self.provenance.insert(var_name.to_string(), ToolProvenance {
                prompt: raw.clone(),
                principal,
                depends_on: deps,
            });
        }
    }

    /// Get the causal chain of tool calls that contributed to a variable.
    /// Returns variables ordered from most proximate to most distant cause.
    pub fn causal_chain(&self, var_name: &str) -> Vec<String> {
        let mut chain = Vec::new();
        let mut visited = std::collections::HashSet::new();
        self.collect_causes(var_name, &mut chain, &mut visited);
        chain
    }

    fn collect_causes(&self, var_name: &str, chain: &mut Vec<String>, visited: &mut std::collections::HashSet<String>) {
        if !visited.insert(var_name.to_string()) {
            return;
        }
        if let Some(prov) = self.provenance.get(var_name) {
            chain.push(var_name.to_string());
            for dep in &prov.depends_on {
                self.collect_causes(dep, chain, visited);
            }
        }
    }

    // -----------------------------------------------------------------------
    // String interpolation
    // -----------------------------------------------------------------------

    /// Interpolate `{var}` references in a prompt string.
    fn interpolate_prompt(&self, prompt: &Prompt) -> String {
        match prompt {
            Prompt::Lit(lit) => self.interpolate_str(&lit.value),
        }
    }

    /// Replace `{name}` patterns in a string with values from the environment.
    fn interpolate_str(&self, s: &str) -> String {
        self.interpolate_str_tracking(s).0
    }

    /// Interpolate and also return the list of referenced variable names.
    fn interpolate_str_tracking(&self, s: &str) -> (String, Vec<String>) {
        let mut result = String::new();
        let mut referenced = Vec::new();
        let mut chars = s.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '{' {
                let mut var_name = String::new();
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                    var_name.push(c);
                }
                referenced.push(var_name.clone());
                if let Some((val, _)) = self.env.get(&var_name) {
                    match val {
                        JsonValue::String(s) => result.push_str(s),
                        other => result.push_str(&other.to_string()),
                    }
                } else {
                    result.push('{');
                    result.push_str(&var_name);
                    result.push('}');
                }
            } else {
                result.push(ch);
            }
        }
        (result, referenced)
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn as_bool(val: &JsonValue) -> Result<bool, InterpreterError> {
    val.as_bool().ok_or_else(|| InterpreterError::TypeMismatch(
        format!("expected bool, got {val}")
    ))
}

/// Infer a syntax::Type from a runtime JSON value (best-effort).
fn json_to_type(val: &JsonValue) -> Type {
    match val {
        JsonValue::Null => Type::Unit,
        JsonValue::Bool(_) => Type::Bool,
        JsonValue::Number(_) => Type::Size,
        JsonValue::String(_) => Type::String,
        JsonValue::Array(items) => {
            let inner = items.first().map(json_to_type).unwrap_or(Type::String);
            Type::Array(Box::new(inner))
        }
        JsonValue::Object(map) => {
            let fields = map.iter().map(|(k, v)| {
                Field {
                    name: Ident { name: k.clone(), span: Span::dummy() },
                    ty: json_to_type(v),
                }
            }).collect();
            Type::Record(fields)
        }
    }
}

async fn cmp_op<I: InputProvider>(
    interp: &mut Interpreter<I>,
    l: &Expr,
    r: &Expr,
    op: fn(f64, f64) -> bool,
) -> Result<JsonValue, InterpreterError> {
    let lv = interp.eval(l).await?;
    let rv = interp.eval(r).await?;
    let ln = lv.as_f64().ok_or_else(|| InterpreterError::TypeMismatch("expected number".into()))?;
    let rn = rv.as_f64().ok_or_else(|| InterpreterError::TypeMismatch("expected number".into()))?;
    Ok(JsonValue::Bool(op(ln, rn)))
}

// ---------------------------------------------------------------------------
// Lvalue helpers (field/index assignment)
// ---------------------------------------------------------------------------

/// A segment in a static lvalue path. Index segments defer evaluation.
enum LvalueSegment<'a> {
    Field(String),
    Index(&'a Expr),
}

/// A fully resolved path operation (indices evaluated to usize).
enum ResolvedPathOp {
    Field(String),
    Index(usize),
}

/// Decompose an lvalue expression into its root variable name and a sequence
/// of path segments. Index sub-expressions are captured but not yet evaluated.
fn collect_lvalue_path<'a>(expr: &'a Expr) -> Result<(String, Vec<LvalueSegment<'a>>), InterpreterError> {
    match expr {
        Expr::Var(ident) => Ok((ident.name.clone(), vec![])),
        Expr::FieldAccess { base, field } => {
            let (root, mut path) = collect_lvalue_path(base)?;
            path.push(LvalueSegment::Field(field.name.clone()));
            Ok((root, path))
        }
        Expr::Index { base, index } => {
            let (root, mut path) = collect_lvalue_path(base)?;
            path.push(LvalueSegment::Index(index));
            Ok((root, path))
        }
        _ => Err(InterpreterError::TypeMismatch("invalid assignment target".into())),
    }
}

/// Navigate a JSON value along the given path and set the leaf to `value`.
fn set_nested(root: &mut JsonValue, path: &[ResolvedPathOp], value: JsonValue) -> Result<(), InterpreterError> {
    if path.is_empty() {
        *root = value;
        return Ok(());
    }
    let (head, tail) = path.split_first().unwrap();
    match head {
        ResolvedPathOp::Field(name) => {
            let obj = root.as_object_mut()
                .ok_or_else(|| InterpreterError::TypeMismatch("expected record".into()))?;
            let entry = obj.entry(name.clone()).or_insert(JsonValue::Null);
            set_nested(entry, tail, value)
        }
        ResolvedPathOp::Index(i) => {
            let arr = root.as_array_mut()
                .ok_or_else(|| InterpreterError::TypeMismatch("expected array".into()))?;
            let entry = arr.get_mut(*i)
                .ok_or_else(|| InterpreterError::IndexOutOfBounds(*i))?;
            set_nested(entry, tail, value)
        }
    }
}

// ---------------------------------------------------------------------------
// JavaScript evaluation via Boa
// ---------------------------------------------------------------------------

impl<I: InputProvider> Interpreter<I> {
    /// Evaluate a JavaScript expression using the persistent Boa context
    /// and convert the result to a JSON value.
    fn eval_js(&mut self, code: &str) -> Result<JsonValue, InterpreterError> {
        // Sync HADL env vars into JS global scope
        for (name, (value, _)) in &self.env {
            let js_val = json_to_js(value, &mut self.js_context)?;
            self.js_context.register_global_property(
                boa_engine::js_string!(name.as_str()),
                js_val,
                boa_engine::property::Attribute::all(),
            ).map_err(|e| InterpreterError::JsError(format!("Failed to set {name}: {e}")))?;
        }

        // Evaluate the JS expression
        let result = self.js_context.eval(boa_engine::Source::from_bytes(code))
            .map_err(|e| InterpreterError::JsError(format!("js `{}`: {}", code, e)))?;

        // Write back mutable HADL variables that may have been modified in JS
        let mutable_vars: Vec<String> = self.env.iter()
            .filter(|(_, (_, mutable))| *mutable)
            .map(|(name, _)| name.clone())
            .collect();

        for name in mutable_vars {
            let js_val = self.js_context.eval(
                boa_engine::Source::from_bytes(&name)
            );
            if let Ok(val) = js_val {
                if let Ok(json_val) = js_to_json(&val, &mut self.js_context) {
                    self.env.insert(name, (json_val, true));
                }
            }
        }

        js_to_json(&result, &mut self.js_context)
    }
}

/// Convert a serde_json::Value to a Boa JsValue.
fn json_to_js(val: &JsonValue, ctx: &mut boa_engine::Context) -> Result<boa_engine::JsValue, InterpreterError> {
    match val {
        JsonValue::Null => Ok(boa_engine::JsValue::null()),
        JsonValue::Bool(b) => Ok(boa_engine::JsValue::from(*b)),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(boa_engine::JsValue::from(i as f64))
            } else {
                Ok(boa_engine::JsValue::from(n.as_f64().unwrap_or(0.0)))
            }
        }
        JsonValue::String(s) => Ok(boa_engine::JsValue::from(boa_engine::js_string!(s.as_str()))),
        JsonValue::Array(arr) => {
            let js_arr = boa_engine::object::builtins::JsArray::new(ctx);
            for elem in arr {
                let js_elem = json_to_js(elem, ctx)?;
                js_arr.push(js_elem, ctx)
                    .map_err(|e| InterpreterError::JsError(format!("Failed to push array element: {e}")))?;
            }
            Ok(js_arr.into())
        }
        JsonValue::Object(obj) => {
            let js_obj = boa_engine::JsObject::with_null_proto();
            for (key, val) in obj {
                let js_val = json_to_js(val, ctx)?;
                js_obj.set(
                    boa_engine::property::PropertyKey::from(boa_engine::js_string!(key.as_str())),
                    js_val,
                    false,
                    ctx,
                ).map_err(|e| InterpreterError::JsError(format!("Failed to set property {key}: {e}")))?;
            }
            Ok(js_obj.into())
        }
    }
}

/// Convert a Boa JsValue to a serde_json::Value.
fn js_to_json(val: &boa_engine::JsValue, ctx: &mut boa_engine::Context) -> Result<JsonValue, InterpreterError> {
    if val.is_null() || val.is_undefined() {
        Ok(JsonValue::Null)
    } else if let Some(b) = val.as_boolean() {
        Ok(JsonValue::Bool(b))
    } else if let Some(n) = val.as_number() {
        if n.is_nan() {
            Err(InterpreterError::JsError("JavaScript returned NaN".into()))
        } else if n.is_infinite() {
            Err(InterpreterError::JsError("JavaScript returned Infinity".into()))
        } else if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
            // Integer-valued float → store as integer for HADL Size compatibility
            Ok(JsonValue::Number((n as i64).into()))
        } else {
            Ok(JsonValue::Number(serde_json::Number::from_f64(n)
                .ok_or_else(|| InterpreterError::JsError("Number conversion failed".into()))?))
        }
    } else if let Some(s) = val.as_string() {
        Ok(JsonValue::String(s.to_std_string_escaped()))
    } else if val.is_callable() {
        Err(InterpreterError::JsError("Cannot convert JavaScript function to HADL value".into()))
    } else if val.is_symbol() {
        Err(InterpreterError::JsError("Cannot convert JavaScript Symbol to HADL value".into()))
    } else if val.is_object() {
        // Try to serialize via JSON.stringify
        let json_opt = val.to_json(ctx)
            .map_err(|e| InterpreterError::JsError(format!("Failed to serialize JS value: {e}")))?;
        Ok(json_opt.unwrap_or(JsonValue::Null))
    } else {
        Ok(JsonValue::String(val.display().to_string()))
    }
}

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

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    struct MockInput(Vec<String>);

    #[async_trait]
    impl InputProvider for MockInput {
        async fn prompt(&self, _msg: &str) -> Result<String, RuntimeError> {
            Ok(self.0.first().cloned().unwrap_or_default())
        }
    }

    fn make_ctx(inputs: Vec<String>) -> InterpreterContext<MockInput> {
        InterpreterContext {
            input_provider: Arc::new(MockInput(inputs)),
            copilot_client: None,
            policy_validator: None,
            event_tx: None,
        }
    }

    fn parse_program(src: &str) -> Program {
        syntax::parse_program(src).expect("parse failed")
    }

    #[tokio::test]
    async fn eval_string_lit() {
        let prog = parse_program(r#"workflow f() -> String { "hello" }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("hello".into()));
    }

    #[tokio::test]
    async fn eval_size_lit() {
        let prog = parse_program(r#"workflow f() -> Size { 42 }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::Number(42.into()));
    }

    #[tokio::test]
    async fn eval_bool_lit() {
        let prog = parse_program(r#"workflow f() -> Bool { true }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::Bool(true));
    }

    #[tokio::test]
    async fn eval_let_and_var() {
        let prog = parse_program(r#"
            workflow f() -> String {
                let x = "hello"
                x
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("hello".into()));
    }

    #[tokio::test]
    async fn eval_mutable_assign() {
        let prog = parse_program(r#"
            workflow f() -> String {
                var x = "hello"
                x = "world"
                x
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("world".into()));
    }

    #[tokio::test]
    async fn eval_if_else() {
        let prog = parse_program(r#"
            workflow f() -> String {
                if (true) { "yes" } else { "no" }
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("yes".into()));
    }

    #[tokio::test]
    async fn eval_while() {
        let prog = parse_program(r#"
            workflow f() -> Size {
                var i = 0
                while (i < 3) {
                    i = 3
                }
                i
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::Number(3.into()));
    }

    #[tokio::test]
    async fn eval_for() {
        let prog = parse_program(r#"
            workflow f() -> [Size] {
                let items = [1, 2, 3]
                for x in items { x }
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::Array(vec![
            JsonValue::Number(1.into()),
            JsonValue::Number(2.into()),
            JsonValue::Number(3.into()),
        ]));
    }

    #[tokio::test]
    async fn eval_record() {
        let prog = parse_program(r#"
            workflow f() -> { name: String, age: Size } {
                { name = "Alice", age = 30 }
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result["name"], JsonValue::String("Alice".into()));
        assert_eq!(result["age"], JsonValue::Number(30.into()));
    }

    #[tokio::test]
    async fn eval_field_access() {
        let prog = parse_program(r#"
            workflow f() -> String {
                let r = { name = "Alice", age = 30 }
                r.name
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("Alice".into()));
    }

    #[tokio::test]
    async fn eval_index() {
        let prog = parse_program(r#"
            workflow f() -> Size {
                let arr = [10, 20, 30]
                arr[1]
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::Number(20.into()));
    }

    #[tokio::test]
    async fn eval_comparisons() {
        let prog = parse_program(r#"
            workflow f() -> Bool { 1 == 1 }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        assert_eq!(interp.run(&prog, &HashMap::new()).await.unwrap(), JsonValue::Bool(true));
    }

    #[tokio::test]
    async fn eval_user_prompt() {
        let prog = parse_program(r#"
            workflow f() -> String {
                user "What is your name?"
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec!["Alice".into()]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("Alice".into()));
    }

    #[tokio::test]
    async fn eval_interpolation() {
        let prog = parse_program(r#"
            workflow f() -> String {
                let name = "world"
                user "Hello {name}!"
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec!["ok".into()]));
        // Just check it doesn't crash — the prompt should be "Hello world!"
        let _ = interp.run(&prog, &HashMap::new()).await.unwrap();
    }

    #[tokio::test]
    async fn eval_record_update() {
        let prog = parse_program(r#"
            workflow f() -> { name: String, age: Size } {
                let r = { name = "Alice", age = 30 }
                { r | name = "Bob" }
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result["name"], JsonValue::String("Bob".into()));
        assert_eq!(result["age"], JsonValue::Number(30.into()));
    }

    #[tokio::test]
    async fn eval_seq() {
        let prog = parse_program(r#"
            workflow f() -> Size {
                "ignored"
                42
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::Number(42.into()));
    }

    // --- Tool / Agent fallback (no copilot client) ---

    #[tokio::test]
    async fn tool_fallback_without_client() {
        let prog = parse_program(r#"workflow f() -> String { tool "do something" }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("[tool result for: do something]".into()));
    }

    #[tokio::test]
    async fn agent_fallback_without_client() {
        let prog = parse_program(r#"workflow f() -> String { agent "plan a trip" }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("[agent result for: plan a trip]".into()));
    }

    #[tokio::test]
    async fn tool_with_interpolation() {
        let prog = parse_program(r#"
            workflow f() -> String {
                let name = "rust"
                tool "search for {name}"
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("[tool result for: search for rust]".into()));
    }

    // --- Event emission ---

    #[tokio::test]
    async fn events_emitted_during_run() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let ctx = InterpreterContext {
            input_provider: Arc::new(MockInput(vec!["alice".into()])),
            copilot_client: None,
            policy_validator: None,
            event_tx: Some(tx),
        };
        let prog = parse_program(r#"
            workflow greet() -> String {
                let name = user "your name?"
                tool "greet {name}"
            }
        "#);
        let mut interp = Interpreter::new(ctx);
        let _ = interp.run(&prog, &HashMap::new()).await.unwrap();

        let mut events = Vec::new();
        while let Ok(e) = rx.try_recv() {
            events.push(e);
        }

        // Should have: Started, WorkflowEntered, UserPrompt, UserInput, ToolExecuting, ToolComplete, Completed
        assert!(events.iter().any(|e| matches!(e, RuntimeEvent::Started)));
        assert!(events.iter().any(|e| matches!(e, RuntimeEvent::WorkflowEntered(_))));
        assert!(events.iter().any(|e| matches!(e, RuntimeEvent::UserPrompt(_))));
        assert!(events.iter().any(|e| matches!(e, RuntimeEvent::ToolExecuting(d) if d.contains("alice"))));
        assert!(events.iter().any(|e| matches!(e, RuntimeEvent::Completed(_))));
    }

    // --- Policy enforcement ---

    #[tokio::test]
    async fn no_policy_allows_tool() {
        // With no policy validator, tools should execute normally
        let prog = parse_program(r#"workflow f() -> String { tool "allowed" }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn policy_deny_produces_error() {
        use policy::{PolicySpec, Policy, Effect, PrincipalPattern, ActionPattern, ResourcePattern};
        // Create a policy that forbids all ExecutePlugin actions
        let spec = PolicySpec {
            version: "1.0".into(),
            policies: vec![
                Policy {
                    id: "deny-all-tools".into(),
                    description: "deny everything".into(),
                    effect: Effect::Forbid,
                    principal: PrincipalPattern::Any,
                    action: ActionPattern::Any,
                    resource: ResourcePattern::Any,
                    conditions: vec![],
                },
            ],
            enforcement: Default::default(),
        };
        let validator = Arc::new(CedarValidator::new(spec).unwrap());

        let ctx = InterpreterContext {
            input_provider: Arc::new(MockInput(vec![])),
            copilot_client: None,
            policy_validator: Some(validator),
            event_tx: None,
        };
        let prog = parse_program(r#"workflow f() -> String { tool "forbidden" }"#);
        let mut interp = Interpreter::new(ctx);
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, InterpreterError::PolicyViolation(_)));
    }

    // --- Error variants ---

    #[tokio::test]
    async fn undefined_variable_error() {
        let prog = parse_program(r#"workflow f() -> String { x }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(matches!(result, Err(InterpreterError::UndefinedVariable(_))));
    }

    #[tokio::test]
    async fn assign_to_immutable_error() {
        let prog = parse_program(r#"
            workflow f() -> String {
                let x = "a"
                x = "b"
                x
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(matches!(result, Err(InterpreterError::AssignToImmutable(_))));
    }

    #[tokio::test]
    async fn no_workflow_error() {
        let prog = parse_program(r#"type Foo = { x: String }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(matches!(result, Err(InterpreterError::NoWorkflow)));
    }

    #[tokio::test]
    async fn js_vars_persist() {
        let prog = parse_program(r#"
    workflow f() -> Size {
        let x: Size = js 10
        let y: Size = js x + 5
        y
    }
    "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        // JS numbers may be returned as integer or float representation
        assert_eq!(result.as_f64().unwrap(), 15.0);
    }

    // --- JavaScript error handling ---

    #[tokio::test]
    async fn js_nan_error() {
        let prog = parse_program(r#"workflow f() -> Size { let x: Size = js 0/0 ; x }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, InterpreterError::JsError(_)));
        assert!(err.to_string().contains("NaN"));
    }

    #[tokio::test]
    async fn js_infinity_error() {
        let prog = parse_program(r#"workflow f() -> Size { let x: Size = js 1/0 ; x }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, InterpreterError::JsError(_)));
        assert!(err.to_string().contains("Infinity"));
    }

    #[tokio::test]
    async fn js_negative_infinity_error() {
        let prog = parse_program(r#"workflow f() -> Size { let x: Size = js -1/0 ; x }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, InterpreterError::JsError(_)));
        assert!(err.to_string().contains("Infinity"));
    }

    #[tokio::test]
    async fn js_function_error() {
        let prog = parse_program(r#"workflow f() -> String { let x = js (function(){}) ; x }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, InterpreterError::JsError(_)));
        assert!(err.to_string().contains("function"));
    }

    #[tokio::test]
    async fn js_symbol_error() {
        let prog = parse_program(r#"workflow f() -> String { let x = js Symbol("s") ; x }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, InterpreterError::JsError(_)));
        assert!(err.to_string().contains("Symbol"));
    }

    #[tokio::test]
    async fn js_syntax_error_includes_code() {
        let prog = parse_program(r#"workflow f() -> Size { let x: Size = js @@@ ; x }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, InterpreterError::JsError(_)));
        // The error message should include the failing JS code
        assert!(err.to_string().contains("@@@"));
    }

    #[tokio::test]
    async fn js_valid_number_ok() {
        let prog = parse_program(r#"workflow f() -> Size { let x: Size = js 2 + 3 ; x }"#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        // JS numbers may be returned as integer or float representation
        assert_eq!(result.as_f64().unwrap(), 5.0);
    }

    #[tokio::test]
    async fn js_writeback_mutable() {
        let prog = parse_program(r#"
            workflow f() -> Size {
                var x: Size = 5
                let _: Size = js x = 10
                x
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::from(10));
    }

    #[tokio::test]
    async fn js_writeback_immutable_unchanged() {
        let prog = parse_program(r#"
            workflow f() -> Size {
                let x: Size = 5
                let _: Size = js x = 99
                x
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::from(5));
    }

    // --- Field / index assignment tests ---

    #[tokio::test]
    async fn eval_field_assign() {
        let prog = parse_program(r#"
            workflow f() -> String {
                var person = { name = "John" }
                person.name = "Jane"
                person.name
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("Jane".into()));
    }

    #[tokio::test]
    async fn eval_index_assign() {
        let prog = parse_program(r#"
            workflow f() -> Size {
                var arr = [1, 2, 3]
                arr[0] = 42
                arr[0]
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::Number(42.into()));
    }

    #[tokio::test]
    async fn eval_nested_field_assign() {
        let prog = parse_program(r#"
            workflow f() -> String {
                var person = { name = "John", address = { city = "SF" } }
                person.address.city = "NYC"
                person.address.city
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("NYC".into()));
    }

    #[tokio::test]
    async fn eval_mixed_field_index_assign() {
        let prog = parse_program(r#"
            workflow f() -> String {
                var data = { items = ["a", "b", "c"] }
                data.items[1] = "z"
                data.items[1]
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::String("z".into()));
    }

    #[tokio::test]
    async fn eval_field_assign_preserves_other_fields() {
        let prog = parse_program(r#"
            workflow f() -> { name: String, age: Size } {
                var person = { name = "John", age = 30 }
                person.name = "Jane"
                person
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result["name"], JsonValue::String("Jane".into()));
        assert_eq!(result["age"], JsonValue::Number(30.into()));
    }

    #[tokio::test]
    async fn eval_index_assign_preserves_other_elements() {
        let prog = parse_program(r#"
            workflow f() -> [Size] {
                var arr = [10, 20, 30]
                arr[1] = 99
                arr
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await.unwrap();
        assert_eq!(result, JsonValue::Array(vec![
            JsonValue::Number(10.into()),
            JsonValue::Number(99.into()),
            JsonValue::Number(30.into()),
        ]));
    }

    #[tokio::test]
    async fn field_assign_to_immutable_error() {
        let prog = parse_program(r#"
            workflow f() -> String {
                let person = { name = "John" }
                person.name = "Jane"
                person.name
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        match result.unwrap_err() {
            InterpreterError::AssignToImmutable(name) => assert_eq!(name, "person"),
            other => panic!("Expected AssignToImmutable, got: {other:?}"),
        }
    }

    #[tokio::test]
    async fn index_assign_to_immutable_error() {
        let prog = parse_program(r#"
            workflow f() -> Size {
                let arr = [1, 2, 3]
                arr[0] = 42
                arr[0]
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        match result.unwrap_err() {
            InterpreterError::AssignToImmutable(name) => assert_eq!(name, "arr"),
            other => panic!("Expected AssignToImmutable, got: {other:?}"),
        }
    }

    #[tokio::test]
    async fn eval_index_assign_out_of_bounds() {
        let prog = parse_program(r#"
            workflow f() -> Size {
                var arr = [1, 2, 3]
                arr[10] = 42
                arr[0]
            }
        "#);
        let mut interp = Interpreter::new(make_ctx(vec![]));
        let result = interp.run(&prog, &HashMap::new()).await;
        assert!(result.is_err());
        match result.unwrap_err() {
            InterpreterError::IndexOutOfBounds(i) => assert_eq!(i, 10),
            other => panic!("Expected IndexOutOfBounds, got: {other:?}"),
        }
    }
}
