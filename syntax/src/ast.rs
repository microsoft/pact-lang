use serde::{Serialize, Deserialize};
use std::fmt;

// ---------------------------------------------------------------------------
// Source spans
// ---------------------------------------------------------------------------

/// A source location span (byte offsets into the source text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// A dummy span for synthetic nodes.
    pub fn dummy() -> Self {
        Self { start: 0, end: 0 }
    }
}

// ---------------------------------------------------------------------------
// Top-level
// ---------------------------------------------------------------------------

/// A complete HADL program: pragmas followed by declarations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    pub pragmas: Vec<Pragma>,
    pub declarations: Vec<Declaration>,
}

/// A pragma directive, e.g. `@policy "path/to/policy.json"`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Pragma {
    Policy(LitStr),
    Retries(u64),
}

/// A top-level declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Declaration {
    Workflow(WorkflowDecl),
    Type(TypeDecl),
}

/// `workflow name(params) -> type { expr }`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret_type: Type,
    pub body: Expr,
}

/// `type name = type`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeDecl {
    pub name: Ident,
    pub ty: Type,
}

/// A named parameter: `name: type`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Param {
    pub name: Ident,
    pub ty: Type,
}

// ---------------------------------------------------------------------------
// Identifiers and literals
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LitStr {
    pub value: String,
    pub span: Span,
    /// Parsed interpolation parts. Empty for non-interpolated strings.
    pub parts: Vec<StringPart>,
}

/// A segment of an interpolated string.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum StringPart {
    /// Plain text.
    Literal(String),
    /// `` `code` `` — a JavaScript expression to evaluate.
    JsExpr(String),
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Type {
    /// `()` — the unit type for void expressions
    Unit,
    /// `String`
    String,
    /// `Number` — JS-like: signed, may be fractional (stored as f64).
    Number,
    /// `Bool`
    Bool,
    /// `Schema` (JSON Schema value)
    Schema,
    /// `Policy` (Cedar policy value)
    Policy,
    /// `(T -> T)`
    Arrow(Box<Type>, Box<Type>),
    /// A reference to a user-defined type name.
    Named(Ident),
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Expr {
    // --- Literals ---
    /// `"hello"`
    StringLit(LitStr),
    /// `42`, `-3`, `3.14`, `-2.5e10` — JS-like number literal.
    NumberLit { value: f64, span: Span },
    /// `true` / `false`
    BoolLit { value: bool, span: Span },

    // --- Bindings & control flow ---
    /// `let name (: type)? = expr` or `var name (: type)? = expr`
    Let { name: Ident, ty: Option<Type>, value: Box<Expr>, mutable: bool },
    /// `name = expr` — reassign a mutable variable
    Assign { target: Ident, value: Box<Expr> },
    /// `for item in collection { body }`
    For { item: Ident, collection: Box<Expr>, body: Box<Expr> },
    /// `while (cond) { body }`
    While { cond: Box<Expr>, body: Box<Expr> },
    /// `if (cond) { then } else { else }` — else branch is optional
    If { cond: Box<Expr>, then_body: Box<Expr>, else_body: Option<Box<Expr>> },

    // --- Prompts ---
    /// `ask "prompt"` — prompt user, read input, returns String
    Ask(Prompt),
    /// `say "message"` — print message to user, returns Unit
    Say(Prompt),
    /// `tool "description" [as "name" | as var]`
    Tool { prompt: Prompt, principal: Option<PrincipalRef> },
    /// `agent "instruction" [as "name" | as var]`
    Agent { prompt: Prompt, principal: Option<PrincipalRef> },

    // --- JavaScript interop ---
    /// `js <expression>` — evaluate JavaScript and return a HADL value
    Js(JsExpr),

    // --- Policy enforcement ---
    /// `enforce policy_var` — install a Policy value into the active policy configuration
    Enforce { policy: Ident },

    // --- Workflow evaluation ---
    /// `eval wf(arg1, arg2)` — evaluate a first-class workflow value
    Eval { func: Box<Expr>, args: Vec<Expr> },

    // --- Operators ---
    /// `expr == expr`
    Eq(Box<Expr>, Box<Expr>),
    /// `expr != expr`
    NotEq(Box<Expr>, Box<Expr>),
    /// `expr < expr`
    Lt(Box<Expr>, Box<Expr>),
    /// `expr <= expr`
    Le(Box<Expr>, Box<Expr>),
    /// `expr > expr`
    Gt(Box<Expr>, Box<Expr>),
    /// `expr >= expr`
    Ge(Box<Expr>, Box<Expr>),

    // --- Names & sequencing ---
    /// Variable reference
    Var(Ident),
    /// `expr ; expr ; ...` — last is the return value
    Seq(Vec<Expr>),
}

/// A principal reference in an `as` clause.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PrincipalRef {
    /// `as "analyst"` — static string literal
    Lit(LitStr),
    /// `as role` — dynamic variable reference
    Var(Ident),
}

/// The argument to a prompt: a string literal with `{var}` interpolation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Prompt {
    /// `"string literal"` with `{var}` interpolation
    Lit(LitStr),
}

/// A JavaScript expression embedded in HADL.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsExpr {
    pub code: String,
    pub span: Span,
}

// ---------------------------------------------------------------------------
// Display impls
// ---------------------------------------------------------------------------

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Unit => write!(f, "()"),
            Type::String => write!(f, "String"),
            Type::Number => write!(f, "Number"),
            Type::Bool => write!(f, "Bool"),
            Type::Schema => write!(f, "Schema"),
            Type::Policy => write!(f, "Policy"),
            Type::Arrow(a, r) => write!(f, "({a} -> {r})"),
            Type::Named(ident) => write!(f, "{}", ident.name),
        }
    }
}
