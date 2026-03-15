# HADL - Copilot Instructions

## Build & Test Commands

```bash
# Build entire workspace
cargo build

# Run all tests
cargo test

# Run tests for a specific crate
cargo test -p types
cargo test -p graph
cargo test -p runtime
cargo test -p plugin
cargo test -p syntax
cargo test -p typecheck
cargo test -p parser

# Run a single test by name
cargo test test_example_graph

# Build all eDSL examples
cargo build --examples -p runtime

# Install CLI locally
cargo install --path cli

# Run with TUI dashboard (JSON graph, legacy)
hadl tui examples/schema.json

# Run headless (JSON graph, legacy)
hadl run examples/schema.json
```

## Architecture

HADL is a runtime for executing agentic programs as directed graphs, built on the Copilot SDK. Programs are written in an expression-based Rust eDSL (`hadl!` macro) that compiles to graph IR.

### Workspace Crates (dependency order)

1. **`types`** - Core types: `SchemaType`, `Value`, `State`, `Edge`, `RuntimeEvent`, errors
2. **`graph`** - `HadlGraph` using petgraph; JSON serialization for graph files
3. **`syntax`** - AST types (`Program`, `Type`, `Expr`, …), `syn`-based parsing, `Display` impls
4. **`typecheck`** - Bidirectional type checker: `infer`/`check`/`subtype`/`check_program`
5. **`parser`** - Proc-macro crate exporting the `hadl!` macro (parse → typecheck → stub codegen)
5. **`plugin`** - `StateTrait` interface and `PluginManager` for extensible execution
6. **`plugin-js`** - JavaScript plugin via Boa engine
7. **`plugin-bash`** - Shell command plugin via tokio::process
8. **`policy`** - Cedar-based authorization: `(Principal, Action, Resource)` triplets, data lineage
9. **`runtime`** - `HadlRuntime` executes graphs with `InputProvider` trait for user I/O
10. **`dashboard`** - TUI visualization with ratatui
11. **`cli`** - `hadl` binary combining runtime + dashboard

### eDSL Macro Architecture

The `hadl!` proc-macro follows a 4-phase design (parse → typecheck → AST → codegen):

```
hadl! { ... }
    ↓ [syn Parse impls in syntax/src/parse.rs]
syntax::Program (AST)
    ↓ [typecheck::check_program in typecheck/src/lib.rs]
Type-validated AST (compile errors on failure)
    ↓ [codegen — future phase]
HadlGraph builder calls
```

- **`syntax/src/ast.rs`** — AST node types: `Program`, `Declaration`, `WorkflowDecl`, `TypeDecl`, `Type` (10 variants incl. `Unit`), `Expr` (21 variants), `Prompt`, `FieldInit`, plus `Display` for `Type`
- **`syntax/src/parse.rs`** — `impl Parse for T` for all AST nodes, plus expression parser with precedence levels
- **`syntax/src/keywords.rs`** — Custom keyword definitions (`workflow`, `user`, `tool`, `agent`, `parallel`, `var`)
- **`typecheck/src/lib.rs`** — Bidirectional type checker: `TypeEnv`, `TypeError` (13 variants with spans), `infer`/`check`/`subtype`/`check_program`
- **`parser/src/lib.rs`** — Proc-macro entry point: parse → typecheck → emit errors or stub expansion

### Data Flow

```
hadl! { workflow foo(...) -> T { expr } } → syntax::Program (AST) → [future] HadlGraph → HadlRuntime.run()
  - User state  → InputProvider.prompt() → validate → Ok/Err edge
  - Tool state  → Copilot SDK session → tool call → Ok edge
  - Plugin state → PluginManager.execute() → Ok/Err edge
```

### Key Types

- **`State`** enum: `User { prompt, inputs, output }`, `Tool { description, policies, inputs, output }`, `Plugin { plugin_type, command, inputs, output }`
- **`Edge`** struct with `kind: EdgeKind` (Ok/Err) and `binding: String` for data flow
- **`SchemaType`** - JSON Schema ADT with subtyping via `PartialOrd`
- **`Value`** - newtype over `serde_json::Value` with schema validation
- **`HasSchema`** trait - `validate()` + `infer()` implemented by `Value`, `SchemaType`, `HadlGraph`

### eDSL Syntax (expression-based)

```rust
hadl! {
    // Type declarations
    type Person = { name: String, age: Size }

    // Workflows are typed functions
    workflow greet(name: String) -> String {
        let greeting: String = tool "Hello {name}"
        user "Your greeting: {greeting}"
    }

    // Expressions: let, var, assignment, for, while, if/else, async/await
    // Prompts: user, tool, agent (with string or #antiquotation)
    // Data: records { k = v }, arrays [a, b], update { r | k = v }
    // Operators: ==, !=, <, <=, >, >=, .field, [index]
    // Sequencing: newlines or explicit ";"
}
```

## Key Conventions

### eDSL Parser Design (syntax/ crate)

- Expression-based grammar: everything returns a value; newlines separate expressions (`;` also works)
- `let` is immutable, `var` is mutable; `name = expr` reassigns mutable variables
- `if` has optional `else` branch (no else → side-effect only)
- AST types in `ast.rs` depend on `syn::Expr` for antiquotation and `proc_macro2::Span` for source locations
- `impl Parse` for all AST nodes lives in `parse.rs` with helper functions
- Parsing precedence: primary → postfix (`.field`, `[i]`) → comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`) → sequencing (`;`)
- Record disambiguation: type uses `:` (`{ name: String }`), expr uses `=` (`{ name = "John" }`), update uses `|` (`{ r | name = "Matt" }`)
- `syn::Expr` doesn't impl Debug → manual Debug impl for `Prompt` enum
- String interpolation `{var}` in `LitStr` is stored as-is; resolution is a codegen concern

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
- **`TypeError`**: 14 variants with `thiserror::Error`, all carrying `proc_macro2::Span` for precise compile errors
- **Two-pass `check_program`**: collect type + workflow declarations, then check each workflow body

### Plugin Implementation

Plugins implement `StateTrait`:

```rust
#[async_trait]
impl StateTrait for MyPlugin {
    fn plugin_type(&self) -> &'static str { "my_type" }
    async fn eval(&self, command: &str, inputs: &HashMap<String, Value>,
                  output_schema: &SchemaType, events: PluginEventSender)
        -> Result<Value, RuntimeError>;
}
```

Register via `PluginManager::register(Arc::new(MyPlugin))`.

### Error Handling

- Use `types::RuntimeError` variants for runtime failures
- `StatefulError` wraps `RuntimeError` with node context
- Validation errors use `types::ValidationError`
- All errors derive `thiserror::Error`

### Async Runtime

- Tokio async throughout; `#[tokio::main]` in CLI
- `InputProvider` trait is async for TUI integration
- Plugins receive `PluginEventSender` channel for streaming stdout/stderr

### Testing

- Unit tests in each crate under `#[cfg(test)]`
- Parser tests use `syn::parse_str::<T>()` pattern for individual constructs
- 70 inline parser tests + 10 integration tests covering every grammar rule
- 62 type checker tests (literals, bindings, control flow, data, subtyping, oracle, errors)
- Integration tests in `runtime/tests/` and `types/tests/`
- `MockInputProvider` struct (in runtime tests) for testing user interactions
- Property-based tests via `proptest` for schema subtyping invariants
