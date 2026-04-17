//! Bidirectional type checker for HADL.
//!
//! Two modes:
//! - **Synthesis** (`infer`): given `Γ` and `e`, produce type `T`
//! - **Checking** (`check`): given `Γ`, `e`, and expected `T`, validate

use std::collections::HashMap;

use thiserror::Error;

use crate::*;

// ---------------------------------------------------------------------------
// Type environment
// ---------------------------------------------------------------------------

/// Typing context: variable bindings + type declarations.
#[derive(Debug, Clone)]
pub struct TypeEnv {
    /// Variable bindings: name → (type, mutable?)
    vars: HashMap<String, (Type, bool)>,
    /// Type declarations: name → type
    types: HashMap<String, Type>,
}

impl TypeEnv {
    pub fn new() -> Self {
        TypeEnv {
            vars: HashMap::new(),
            types: HashMap::new(),
        }
    }

    pub fn bind(&mut self, name: &str, ty: Type, mutable: bool) {
        self.vars.insert(name.to_string(), (ty, mutable));
    }

    pub fn lookup(&self, name: &str) -> Option<&(Type, bool)> {
        self.vars.get(name)
    }

    pub fn declare_type(&mut self, name: &str, ty: Type) {
        self.types.insert(name.to_string(), ty);
    }

    pub fn resolve_named(&self, name: &str) -> Option<&Type> {
        self.types.get(name)
    }
}

// ---------------------------------------------------------------------------
// Type errors
// ---------------------------------------------------------------------------

/// A span-tagged type error with structured context.
#[derive(Debug, Error)]
pub enum TypeError {
    #[error("undefined variable `{name}`")]
    UndefinedVariable {
        name: String,
        span: Span,
    },

    #[error("undefined type `{name}`")]
    UndefinedType {
        name: String,
        span: Span,
    },

    #[error("type mismatch: expected `{expected}`, found `{found}`")]
    TypeMismatch {
        expected: String,
        found: String,
        span: Span,
        #[source]
        context: Option<Box<TypeError>>,
    },

    #[error("cannot assign to immutable variable `{name}`")]
    AssignToImmutable {
        name: String,
        span: Span,
    },

    #[error("expected array type, found `{found}`")]
    NotAnArray {
        found: String,
        span: Span,
    },

    #[error("condition must be Bool, found `{found}`")]
    NonBoolCondition {
        found: String,
        span: Span,
    },

    #[error("if branches have incompatible types: then `{then_ty}`, else `{else_ty}`")]
    BranchMismatch {
        then_ty: String,
        else_ty: String,
        span: Span,
    },

    #[error("workflow body type `{body_ty}` is not a subtype of declared return type `{ret_ty}`")]
    WorkflowReturnMismatch {
        body_ty: String,
        ret_ty: String,
        span: Span,
    },

    #[error("tool calls require a type annotation (e.g., `let x: String = tool \"...\"`")]
    ToolRequiresAnnotation {
        span: Span,
    },
}

// ---------------------------------------------------------------------------
// Subtyping
// ---------------------------------------------------------------------------

/// Deeply resolve a type — expand Named references and recurse into compound types.
pub fn resolve(env: &TypeEnv, ty: &Type) -> Result<Type, TypeError> {
    match ty {
        Type::Named(ident) => {
            // First, try resolving as a type declaration
            if let Some(resolved) = env.resolve_named(&ident.name) {
                return resolve(env, resolved);
            }
            // If not a type declaration, check if it's a Schema-typed variable
            // (gradual typing: the variable holds a schema that will be resolved at runtime)
            if let Some((Type::Schema, _)) = env.lookup(&ident.name) {
                return Ok(Type::Schema);
            }
            Err(TypeError::UndefinedType {
                name: ident.name.clone(),
                span: ident.span,
            })
        }
        Type::Arrow(a, r) => Ok(Type::Arrow(
            Box::new(resolve(env, a)?),
            Box::new(resolve(env, r)?),
        )),
        _ => Ok(ty.clone()),
    }
}

/// Check if `sub` is a subtype of `sup` (sub ≤ sup).
pub fn subtype(env: &TypeEnv, sub: &Type, sup: &Type) -> Result<bool, TypeError> {
    let sub = resolve(env, sub)?;
    let sup = resolve(env, sup)?;
    Ok(subtype_resolved(&sub, &sup))
}

fn subtype_resolved(sub: &Type, sup: &Type) -> bool {
    match (sub, sup) {
        // Reflexivity for base types
        (Type::Unit, Type::Unit) => true,
        (Type::String, Type::String) => true,
        (Type::Number, Type::Number) => true,
        (Type::Bool, Type::Bool) => true,
        (Type::Schema, Type::Schema) => true,
        (Type::Policy, Type::Policy) => true,

        // Schema is the "unknown" type in gradual typing — compatible with everything.
        // At runtime, concrete schema types will be checked.
        (_, Type::Schema) | (Type::Schema, _) => true,

        // Arrow: contravariant in argument, covariant in return
        (Type::Arrow(a1, r1), Type::Arrow(a2, r2)) => {
            subtype_resolved(a2, a1) && subtype_resolved(r1, r2)
        }

        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Bidirectional type checking
// ---------------------------------------------------------------------------

/// Synthesize (infer) the type of an expression: `Γ ⊢ e ⇒ T`.
pub fn infer(env: &mut TypeEnv, expr: &Expr) -> Result<Type, TypeError> {
    match expr {
        // --- Literals ---
        Expr::StringLit(_) => Ok(Type::String),
        Expr::NumberLit { .. } => Ok(Type::Number),
        Expr::BoolLit { .. } => Ok(Type::Bool),

        // --- Variable lookup ---
        Expr::Var(ident) => {
            env.lookup(&ident.name)
                .map(|(ty, _)| ty.clone())
                .ok_or_else(|| TypeError::UndefinedVariable {
                    name: ident.name.clone(),
                    span: ident.span,
                })
        }

        // --- Sequencing: type of last expression ---
        Expr::Seq(exprs) => {
            let mut ty = Type::Unit;
            for e in exprs {
                ty = infer(env, e)?;
            }
            Ok(ty)
        }

        // --- Let / Var binding ---
        Expr::Let { name, ty, value, mutable } => {
            let val_ty = if let Some(ann) = ty {
                let ann = resolve(env, ann)?;
                // Checking mode: check value against annotation.
                // Tool prompts are oracles — they can return any declared type.
                if !is_oracle(value) {
                    check(env, value, &ann)?;
                }
                ann
            } else {
                infer(env, value)?
            };
            env.bind(&name.name, val_ty, *mutable);
            Ok(Type::Unit)
        }

        // --- Assignment ---
        Expr::Assign { target, value } => {
            let (var_ty, mutable) = env.lookup(&target.name)
                .ok_or_else(|| TypeError::UndefinedVariable {
                    name: target.name.clone(),
                    span: target.span,
                })?
                .clone();
            if !mutable {
                return Err(TypeError::AssignToImmutable {
                    name: target.name.clone(),
                    span: target.span,
                });
            }
            check(env, value, &var_ty)?;
            Ok(Type::Unit)
        }

        // --- Prompts ---
        // Ask and agent always return String.
        // Say returns Unit (print-like, non-blocking).
        // Tool is an oracle — it requires a type annotation.
        Expr::Ask(prompt) | Expr::Agent { prompt, .. } => {
            let _ = prompt; // prompts are plain strings now
            Ok(Type::String)
        }
        Expr::Say(prompt) => {
            let _ = prompt;
            Ok(Type::Unit)
        }
        Expr::Tool { prompt, .. } => {
            Err(TypeError::ToolRequiresAnnotation {
                span: match prompt {
                    Prompt::Lit(lit) => lit.span,
                },
            })
        }

        // --- Js interop: oracle — requires type annotation, just like tool ---
        Expr::Js(js) => Err(TypeError::ToolRequiresAnnotation {
            span: js.span,
        }),

        // --- Eval: eval func(args) — call a first-class workflow ---
        Expr::Eval { func, args } => {
            let func_ty = infer(env, func)?;
            let func_ty = resolve(env, &func_ty)?;
            match func_ty {
                // Arrow type: check args and return result type
                Type::Arrow(param_ty, ret_ty) => {
                    if args.len() != 1 {
                        return Err(TypeError::TypeMismatch {
                            expected: format!("1 argument of type {param_ty}"),
                            found: format!("{} arguments", args.len()),
                            span: span_of(func),
                            context: None,
                        });
                    }
                    check(env, &args[0], &param_ty)?;
                    Ok(*ret_ty)
                }
                // Schema-typed: deferred (gradual typing)
                Type::Schema => Ok(Type::Schema),
                other => Err(TypeError::TypeMismatch {
                    expected: "function type (A -> B)".to_string(),
                    found: other.to_string(),
                    span: span_of(func),
                    context: None,
                }),
            }
        }

        // --- If ---
        Expr::If { cond, then_body, else_body } => {
            // Bidirectional: check condition against Bool (enables `if (tool "...") { }`)
            check(env, cond, &Type::Bool)?;
            match else_body {
                Some(else_expr) => {
                    let then_ty = infer(env, then_body)?;
                    check(env, else_expr, &then_ty)?;
                    Ok(then_ty)
                }
                None => {
                    // No else branch — still type-check then body, return Unit.
                    let _then_ty = infer(env, then_body)?;
                    Ok(Type::Unit)
                }
            }
        }

        // --- While ---
        Expr::While { cond, body } => {
            // Bidirectional: check condition against Bool
            check(env, cond, &Type::Bool)?;
            let _body_ty = infer(env, body)?;
            Ok(Type::Unit)
        }

        // --- For ---
        Expr::For { item, collection, body } => {
            let col_ty = infer(env, collection)?;
            let col_ty = resolve(env, &col_ty)?;
            match col_ty {
                Type::Schema => {
                    env.bind(&item.name, Type::Schema, false);
                    let _body_ty = infer(env, body)?;
                    Ok(Type::Schema)
                }
                other => Err(TypeError::NotAnArray {
                    found: other.to_string(),
                    span: span_of(collection),
                }),
            }
        }

        // --- Enforce: target must be Policy type ---
        Expr::Enforce { policy } => {
            let (ty, _) = env.lookup(&policy.name)
                .ok_or_else(|| TypeError::UndefinedVariable {
                    name: policy.name.clone(),
                    span: policy.span,
                })?
                .clone();
            let resolved_ty = resolve(env, &ty)?;
            if !matches!(resolved_ty, Type::Policy) {
                return Err(TypeError::TypeMismatch {
                    expected: "Policy".to_string(),
                    found: resolved_ty.to_string(),
                    span: policy.span,
                    context: None,
                });
            }
            Ok(Type::Unit)
        }

        // --- Comparison operators: all return Bool ---
        Expr::Eq(_, _) | Expr::NotEq(_, _)
        | Expr::Lt(_, _) | Expr::Le(_, _)
        | Expr::Gt(_, _) | Expr::Ge(_, _) => {
            // Type-check both sides (they should be the same type).
            let (lhs, rhs) = match expr {
                Expr::Eq(l, r) | Expr::NotEq(l, r)
                | Expr::Lt(l, r) | Expr::Le(l, r)
                | Expr::Gt(l, r) | Expr::Ge(l, r) => (l, r),
                _ => unreachable!(),
            };
            let lhs_ty = infer(env, lhs)?;
            check(env, rhs, &lhs_ty)?;
            Ok(Type::Bool)
        }
    }
}

/// Check an expression against an expected type: `Γ ⊢ e ⇐ T`.
///
/// Bidirectional: first try to synthesize, then check subtyping (subsumption).
/// Special cases: tool oracle, if/while propagation.
pub fn check(env: &mut TypeEnv, expr: &Expr, expected: &Type) -> Result<(), TypeError> {
    let expected = resolve(env, expected)?;

    // Oracle rule: tool prompts can produce any type when checked.
    if is_oracle(expr) {
        return Ok(());
    }

    // Sequence: infer all but the last, check the last against expected.
    if let Expr::Seq(exprs) = expr {
        if let Some((last, init)) = exprs.split_last() {
            for e in init {
                infer(env, e)?;
            }
            return check(env, last, &expected);
        }
    }

    // If-else: propagate expected type into both branches.
    if let Expr::If { cond, then_body, else_body } = expr {
        check(env, cond, &Type::Bool)?;
        if let Some(else_expr) = else_body {
            check(env, then_body, &expected)?;
            check(env, else_expr, &expected)?;
        } else {
            // No else: side-effect only, then body can be anything.
            let _ = infer(env, then_body).or_else(|_| check(env, then_body, &expected).map(|_| Type::Unit));
        }
        return Ok(());
    }

    // For: check body in context with schema-typed item binding.
    if let Expr::For { item, collection, body } = expr {
        let col_ty = infer(env, collection)?;
        let col_ty = resolve(env, &col_ty)?;
        match col_ty {
            Type::Schema => {
                env.bind(&item.name, Type::Schema, false);
                infer(env, body)?;
                return Ok(());
            }
            other => {
                return Err(TypeError::NotAnArray {
                    found: other.to_string(),
                    span: span_of(collection),
                });
            }
        }
    }

    // While: body is side-effect, check condition and body with context.
    if let Expr::While { cond, body } = expr {
        check(env, cond, &Type::Bool)?;
        // While body is a side-effect; try to infer, or check against Unit.
        let _ = infer(env, body).or_else(|_| check(env, body, &Type::Unit).map(|_| Type::Unit));
        return Ok(());
    }

    let inferred = infer(env, expr)?;
    let inferred = resolve(env, &inferred)?;

    if subtype_resolved(&inferred, &expected) {
        Ok(())
    } else {
        Err(TypeError::TypeMismatch {
            expected: expected.to_string(),
            found: inferred.to_string(),
            span: span_of(expr),
            context: None,
        })
    }
}

/// Type-check an entire program.
/// Two passes: (1) collect type and workflow declarations, (2) check each workflow body.
pub fn check_program(program: &Program) -> Result<(), Vec<TypeError>> {
    let mut env = TypeEnv::new();
    let mut errors = Vec::new();

    // Pass 1: collect all type and workflow declarations.
    for decl in &program.declarations {
        match decl {
            Declaration::Type(td) => {
                env.declare_type(&td.name.name, td.ty.clone());
            }
            Declaration::Workflow(wd) => {
                // Build the workflow's type: curried arrow if params, else return type.
                let wf_ty = workflow_type(&wd.params, &wd.ret_type);
                env.bind(&wd.name.name, wf_ty, false);
            }
        }
    }

    // Pass 2: type-check each workflow body.
    for decl in &program.declarations {
        if let Declaration::Workflow(wd) = decl {
            let mut body_env = env.clone();

            // Resolve the return type (catch undefined types early).
            let ret_ty = match resolve(&body_env, &wd.ret_type) {
                Ok(t) => t,
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            };

            // Bind parameters.
            for param in &wd.params {
                body_env.bind(&param.name.name, param.ty.clone(), false);
            }

            // Check: body type ≤ return type.
            if let Err(e) = check(&mut body_env, &wd.body, &ret_ty) {
                errors.push(e);
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Type-check an expression against an expected type using a provided environment.
///
/// This is the entry point for **gradual schema typing**: when the interpreter
/// encounters a `Schema`-typed binding at runtime, it converts the schema to a
/// concrete `Type`, updates the environment, and re-typechecks the remaining
/// expressions using this function.
pub fn check_expr(env: &mut TypeEnv, expr: &Expr, expected: &Type) -> Result<(), Vec<TypeError>> {
    match check(env, expr, expected) {
        Ok(()) => Ok(()),
        Err(e) => Err(vec![e]),
    }
}

/// Infer the type of an expression using a provided environment.
///
/// Public wrapper around `infer()` for use by the interpreter during
/// gradual schema re-typechecking.
pub fn infer_expr(env: &mut TypeEnv, expr: &Expr) -> Result<Type, TypeError> {
    infer(env, expr)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build the type for a workflow: curried arrow if params, else just the return type.
fn workflow_type(params: &[Param], ret: &Type) -> Type {
    params.iter().rev().fold(ret.clone(), |acc, p| {
        Type::Arrow(Box::new(p.ty.clone()), Box::new(acc))
    })
}

/// Is this expression a tool prompt (oracle — can return any checked type)?
/// Only `tool` is an oracle. `user` and `agent` always return String.
fn is_oracle(expr: &Expr) -> bool {
    matches!(expr, Expr::Tool { .. } | Expr::Js(..))
}

/// Extract a representative span from an expression (best-effort).
fn span_of(expr: &Expr) -> Span {
    match expr {
        Expr::StringLit(lit) => lit.span,
        Expr::NumberLit { span, .. } => *span,
        Expr::BoolLit { span, .. } => *span,
        Expr::Var(id) => id.span,
        Expr::Let { name, .. } => name.span,
        Expr::Assign { target, .. } => target.span,
        Expr::Enforce { policy } => policy.span,
        Expr::For { item, .. } => item.span,
        Expr::Js(js) => js.span,
        _ => Span::dummy(),
    }
}

// ---------------------------------------------------------------------------
// SchemaType → Type conversion (for gradual schema typing)
// ---------------------------------------------------------------------------

/// Convert a runtime `SchemaType` into a compile-time `Type`.
///
/// This is the bridge for gradual typing: when a `Schema`-typed value is
/// produced at runtime, we convert it to a concrete `Type` and re-typecheck
/// the remainder of the workflow body.
pub fn schema_to_type(schema: &types::SchemaType) -> Type {
    use types::SchemaType;
    match schema {
        SchemaType::Null => Type::Unit,
        SchemaType::Boolean => Type::Bool,
        SchemaType::Integer { .. } => Type::Number,
        SchemaType::Number { .. } => Type::Number,
        SchemaType::String { .. } => Type::String,
        SchemaType::Enum(_) => Type::String,
        SchemaType::Array { .. } => Type::Schema,
        SchemaType::Object { .. } => Type::Schema,
        SchemaType::Ref => Type::Schema,
    }
}
