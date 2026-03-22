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
    /// `{expr}` — a HADL expression to evaluate.
    HadlExpr(Box<Expr>),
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
    /// `Size` (non-negative integer)
    Size,
    /// `Bool`
    Bool,
    /// `Schema` (JSON Schema value)
    Schema,
    /// `[T]`
    Array(Box<Type>),
    /// `(T -> T)`
    Arrow(Box<Type>, Box<Type>),
    /// `{ name: T, ... }`
    Record(Vec<Field>),
    /// A reference to a user-defined type name.
    Named(Ident),
}

/// A field in a record type: `name: type`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Field {
    pub name: Ident,
    pub ty: Type,
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Expr {
    // --- Literals ---
    /// `"hello"`
    StringLit(LitStr),
    /// `42`
    SizeLit { value: u64, span: Span },
    /// `true` / `false`
    BoolLit { value: bool, span: Span },

    // --- Bindings & control flow ---
    /// `let name (: type)? = expr` or `var name (: type)? = expr`
    Let { name: Ident, ty: Option<Type>, value: Box<Expr>, mutable: bool },
    /// `name = expr` — reassign a mutable variable
    Assign { target: Ident, value: Box<Expr> },
    /// `expr.field = expr` — assign to a record field
    FieldAssign { base: Box<Expr>, field: Ident, value: Box<Expr> },
    /// `expr[index] = expr` — assign to an array index
    IndexAssign { base: Box<Expr>, index: Box<Expr>, value: Box<Expr> },
    /// `for item in collection { body }`
    For { item: Ident, collection: Box<Expr>, body: Box<Expr> },
    /// `while (cond) { body }`
    While { cond: Box<Expr>, body: Box<Expr> },
    /// `if (cond) { then } else { else }` — else branch is optional
    If { cond: Box<Expr>, then_body: Box<Expr>, else_body: Option<Box<Expr>> },

    // --- Prompts ---
    /// `user "prompt"`
    User(Prompt),
    /// `tool "description" [as "name"]`
    Tool { prompt: Prompt, principal: Option<LitStr> },
    /// `agent "instruction" [as "name"]`
    Agent { prompt: Prompt, principal: Option<LitStr> },

    // --- JavaScript interop ---
    /// `js <expression>` — evaluate JavaScript and return a HADL value
    Js(JsExpr),

    // --- Workflow evaluation ---
    /// `eval wf(arg1, arg2)` — evaluate a first-class workflow value
    Eval { func: Box<Expr>, args: Vec<Expr> },

    // --- Data constructors ---
    /// `[a, b, c]`
    Array(Vec<Expr>),
    /// `{ name = "John", age = 42 }`
    Record(Vec<FieldInit>),
    /// `{ base | name = "Matt" }`
    RecordUpdate { base: Box<Expr>, updates: Vec<FieldInit> },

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
    /// `expr[index]`
    Index { base: Box<Expr>, index: Box<Expr> },
    /// `expr.field`
    FieldAccess { base: Box<Expr>, field: Ident },

    // --- Names & sequencing ---
    /// Variable reference
    Var(Ident),
    /// `expr ; expr ; ...` — last is the return value
    Seq(Vec<Expr>),
}

/// A field initializer in a record expression: `name = expr`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldInit {
    pub name: Ident,
    pub value: Expr,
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
            Type::Size => write!(f, "Size"),
            Type::Bool => write!(f, "Bool"),
            Type::Schema => write!(f, "Schema"),
            Type::Array(inner) => write!(f, "[{inner}]"),
            Type::Arrow(a, r) => write!(f, "({a} -> {r})"),
            Type::Record(fields) => {
                write!(f, "{{ ")?;
                for (i, field) in fields.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}: {}", field.name.name, field.ty)?;
                }
                write!(f, " }}")
            }
            Type::Named(ident) => write!(f, "{}", ident.name),
        }
    }
}
