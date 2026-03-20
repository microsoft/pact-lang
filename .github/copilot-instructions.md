# HADL - Copilot Instructions

## Build & Test Commands

```bash
# Build entire workspace
cargo build

# Run all tests
cargo test

# Run tests for a specific crate
cargo test -p types
cargo test -p syntax
cargo test -p typecheck
cargo test -p parser
cargo test -p runtime
cargo test -p policy
cargo test -p dashboard
cargo test -p cli

# Run a single test by name
cargo test test_parse_let_binding

# Build all eDSL examples
cargo build --examples -p runtime

# Install CLI locally
cargo install --path cli

# Run a HADL program with TUI dashboard
hadl program.hadl --tui

# Run headless
hadl program.hadl

# Run with Copilot SDK backend and Cedar policy file
hadl program.hadl --copilot --policy policy.json
```

## Architecture

HADL is a runtime for executing agentic programs, built on the Copilot SDK. Programs are written in an expression-based Rust eDSL (`hadl!` macro) that is type-checked at compile time and interpreted via a tree-walking AST interpreter at runtime.

### Workspace Crates (dependency order)

1. **`types`** — `SchemaType`, `Value`, `RuntimeEvent`, `RuntimeError`, `ValidationError`, `HasSchema` trait
2. **`syntax`** — AST types (`Program`, `Type`, `Expr`, …), `syn`-based parsing, `Display`/`ToTokens` impls
3. **`typecheck`** — Bidirectional type checker: `infer`/`check`/`subtype`/`check_program`
4. **`parser`** — Proc-macro crate exporting the `hadl!` macro (parse → typecheck → AST codegen)
5. **`policy`** — Cedar-based authorization: `(Principal, Action, Resource)` triplets evaluated via Cedar policies
6. **`runtime`** — `Interpreter` tree-walks the AST; `InputProvider` trait for user I/O; `CopilotClient` wrapper
7. **`dashboard`** — TUI visualization with ratatui, driven by `RuntimeEvent` channel
8. **`cli`** — `hadl` binary combining runtime + dashboard + policy

### Macro Pipeline

```
hadl! { ... }
    ↓ [syn Parse impls in syntax/src/parse.rs]
syntax::Program (AST)
    ↓ [typecheck::check_program in typecheck/src/lib.rs]
Type-validated AST (compile errors on failure)
    ↓ [ToTokens impls in syntax/src/ast.rs]
Rust code that reconstructs the Program AST at runtime
    ↓ [runtime::Interpreter]
Tree-walking evaluation with Copilot SDK calls
```

The `hadl!` macro type-checks at **compile time** and emits Rust code that builds a `syntax::Program` value. At **runtime**, the `Interpreter` tree-walks this AST — there is no intermediate graph IR.

### Key Source Files

- **`syntax/src/ast.rs`** — AST node types: `Program`, `Declaration`, `WorkflowDecl`, `TypeDecl`, `Type` (9 variants), `Expr` (25 variants), `Prompt`, `FieldInit`
- **`syntax/src/parse.rs`** — `impl Parse for T` for all AST nodes, expression parser with precedence levels
- **`syntax/src/keywords.rs`** — Custom keyword definitions (`workflow`, `user`, `tool`, `agent`, `parallel`, `var`)
- **`typecheck/src/lib.rs`** — `TypeEnv`, `TypeError` (13 variants with spans), `infer`/`check`/`subtype`/`check_program`
- **`parser/src/lib.rs`** — Proc-macro entry point: parse → typecheck → emit errors or `quote!` AST reconstruction
- **`runtime/src/lib.rs`** — `Interpreter`, `InterpreterContext`, `InputProvider` trait, `StdinInput`
- **`runtime/src/copilot.rs`** — `CopilotClient` wrapping the Copilot SDK for tool/agent calls

### Runtime Execution Model

```rust
// InterpreterContext holds all runtime dependencies
InterpreterContext {
    input_provider: Arc<I>,                    // InputProvider impl (StdinInput or TUI)
    copilot_client: Option<Arc<CopilotClient>>,
    policy_validator: Option<Arc<CedarValidator>>,
    event_tx: Option<UnboundedSender<RuntimeEvent>>,
}
```

The `Interpreter` evaluates expressions recursively:
- **`user "prompt"`** → calls `InputProvider::prompt()`, emits `UserPrompt`/`UserInput` events
- **`tool "prompt"`** → calls `CopilotClient::tool_call()`, emits `ToolExecuting`/`ToolComplete` events
- **`agent "prompt"`** → calls `CopilotClient::agent_call()`
- Before tool/agent calls, `check_policy()` validates against Cedar policies if configured
- All values are `serde_json::Value` at runtime

### Key Types (types/ crate)

- **`SchemaType`** — JSON Schema ADT with subtyping via `PartialOrd`
- **`Value`** — newtype over `serde_json::Value` with schema validation
- **`HasSchema`** trait — `validate()` + `infer()` for schema-aware types
- **`RuntimeEvent`** — event enum for dashboard communication (Started, UserPrompt, ToolExecuting, Completed, etc.)
- **`RuntimeError`** / **`ValidationError`** — error types deriving `thiserror::Error`

## Key Conventions

### eDSL Parser Design (syntax/ crate)

- Expression-based grammar: everything returns a value; newlines separate expressions (`;` also works)
- `let` is immutable, `var` is mutable; `name = expr` reassigns mutable variables
- `if` has optional `else` branch (no else → side-effect only)
- AST types in `ast.rs` depend on `syn::Expr` for antiquotation and `proc_macro2::Span` for source locations
- `impl Parse` for all AST nodes lives in `parse.rs` with helper functions
- Parsing precedence: primary → postfix (`.field`, `[i]`) → comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`) → sequencing (`;`)
- Record disambiguation: type uses `:` (`{ name: String }`), expr uses `=` (`{ name = "John" }`), update uses `|` (`{ r | name = "Matt" }`)
- `syn::Expr` doesn't impl `Debug` → manual `Debug` impl for `Prompt` enum
- String interpolation `{var}` in `LitStr` is stored as-is; resolution happens in the interpreter

### Antiquotation

Prompt arguments accept either a string literal or a `#`-prefixed Rust expression (`Prompt::Lit | Prompt::Antiquote`):
- `#ident` — simple Rust variable or path
- `#expr.method()` — method calls, field access
- `#(complex_expr)` — parenthesized for complex expressions (closures, format!, etc.)
- After `#`, `syn::Expr` greedily parses until the next non-expression token

### Bidirectional Type Checking (typecheck/ crate)

- **Two modes**: `infer(env, expr) → Type` (synthesis) and `check(env, expr, expected)` (checking with subsumption)
- **Tool oracle**: `tool` prompts can return any type when checked (`let x: [Task] = tool "..."`). `user`/`agent` always return `String`
- **Tool requires annotation**: `let x = tool "..."` is a type error — tool bindings must have a type annotation (e.g., `let x: String = tool "..."`)
- **Bidirectional conditions**: `if (tool "done?") { }` checks tool against `Bool`
- **Record subtyping**: width (`{a,b} ≤ {a}`), depth (covariant fields), permutation (field order irrelevant — set-of-fields)
- **Array/Async covariance**, arrow contravariance in arg / covariance in return
- **Deep type resolution**: `Named("Foo")` is recursively expanded through type declarations
- **Workflow typing**: `workflow f(a: A, b: B) -> R` gets curried arrow type `(A -> (B -> R))`; body checked `≤ R`
- **`TypeError`**: 13 variants with `thiserror::Error`, all carrying `proc_macro2::Span` for precise compile errors
- **Two-pass `check_program`**: collect type + workflow declarations, then check each workflow body

### Error Handling

- `types::RuntimeError` for runtime failures, `types::ValidationError` for schema validation
- `runtime::InterpreterError` wraps `RuntimeError` with interpreter-specific variants (UndefinedVariable, PolicyViolation, etc.)
- All errors derive `thiserror::Error`

### Async Runtime

- Tokio async throughout; `#[tokio::main]` in CLI
- `InputProvider` trait is async for TUI integration
- `Interpreter::eval()` returns `Pin<Box<dyn Future>>` for recursive async evaluation
- The interpreter emits `RuntimeEvent`s through an unbounded channel for dashboard consumption

### Testing Patterns

- Parser tests use `syn::parse_str::<T>()` for individual constructs (~71 tests in `syntax/src/parse.rs`)
- Runtime integration tests in `runtime/tests/`: `codegen_tests.rs` (end-to-end macro → interpreter) and `roundtrip_tests.rs` (AST reconstruction fidelity)
- Schema tests in `types/tests/`: subtyping laws, validation, JSON↔SchemaType conversion, diagnostics
- Property-based tests via `proptest` in `types/tests/schema_subtyping.rs` for subtyping invariants (reflexivity, transitivity, antisymmetry)
- Test input provider: `MockInput(Vec<String>)` struct defined locally in runtime test files, implements `InputProvider`
