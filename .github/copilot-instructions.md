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
cargo test -p runtime
cargo test -p policy
cargo test -p dashboard
cargo test -p cli

# Run a single test by name
cargo test test_parse_let_binding

# Install CLI locally
cargo install --path cli

# Run a HADL program with TUI dashboard
hadl program.hadl --tui

# Run headless
hadl program.hadl

# Run with Copilot SDK backend and Cedar policy file
hadl program.hadl --copilot --policy policy.json

# Run a HADL example
hadl examples/hello.hadl
```

## Architecture

HADL is a runtime for executing agentic programs, built on the Copilot SDK. Programs are standalone `.hadl` source files parsed at load time by a pest PEG grammar, type-checked, and interpreted via a tree-walking AST interpreter.

### Workspace Crates (dependency order)

1. **`types`** — `SchemaType`, `Value`, `RuntimeEvent`, `RuntimeError`, `ValidationError`, `HasSchema` trait
2. **`syntax`** — AST types (`Program`, `Type`, `Expr`, …), pest PEG grammar (`hadl.pest`), `pest_parse::parse_program`, bidirectional type checker (`syntax::check`)
3. **`policy`** — Cedar-based authorization: `(Principal, Action, Resource)` triplets evaluated via Cedar policies
4. **`runtime`** — `Interpreter` tree-walks the AST; `InputProvider` trait for user I/O; `CopilotClient` wrapper; `boa_engine` for JS expressions; gradual schema typing with provenance-aware retry
5. **`dashboard`** — TUI visualization with ratatui, driven by `RuntimeEvent` channel
6. **`cli`** — `hadl` binary: reads `.hadl` files, resolves `@policy`/`@retries` pragmas, combines runtime + dashboard + policy

### Parser Pipeline

```
.hadl source file
    ↓ [syntax::parse_program in syntax/src/pest_parse.rs]
syntax::Program (AST) + Pragmas
    ↓ [syntax::check::check_program in syntax/src/check.rs]
Type-validated AST (errors on failure)
    ↓ [runtime::Interpreter in runtime/src/lib.rs]
Tree-walking evaluation with Copilot SDK calls
```

The CLI reads `.hadl` files, parses them with the pest PEG grammar into a `syntax::Program` AST, type-checks, then interprets. There is no compile-time macro step — parsing and type checking happen at load time.

### Key Source Files

- **`syntax/hadl.pest`** — PEG grammar: pragmas, types, expressions, JS interop, `as` clauses
- **`syntax/src/ast.rs`** — AST node types: `Program`, `Pragma`, `Declaration`, `WorkflowDecl`, `TypeDecl`, `Type`, `Expr` (including `Js`, `Call` with principals), `Prompt`, `FieldInit`
- **`syntax/src/pest_parse.rs`** — `parse_program()`: pest grammar → AST builder functions
- **`syntax/src/check.rs`** — `TypeEnv`, `TypeError`, `infer`/`check`/`subtype`/`check_program`; also exposes `check_expr`/`infer_expr` for gradual re-typechecking
- **`runtime/src/lib.rs`** — `Interpreter`, `InterpreterContext`, `InputProvider` trait, `eval_js()` for boa_engine JS evaluation
- **`runtime/src/copilot.rs`** — `CopilotClient` wrapping the Copilot SDK for tool/agent calls
- **`cli/src/main.rs`** — CLI entry: parse `.hadl` file, resolve `@policy` pragma, build context, run interpreter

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
- **`ask "prompt"`** → calls `UserComm::recv()`, emits `UserPrompt`/`UserInput` events, returns `String`
- **`say "message"`** → emits `RuntimeEvent::Say(message)`, returns `()` (non-blocking)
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

### Parser Design (syntax/ crate)

- Expression-based grammar: everything returns a value; newlines separate expressions (`;` also works)
- `let` is immutable, `var` is mutable; `name = expr` reassigns mutable variables
- `if` has optional `else` branch (no else → side-effect only)
- AST types in `ast.rs` with `syntax::Span` for source locations
- Pest PEG grammar in `hadl.pest`; builder functions in `pest_parse.rs`
- Parsing precedence: primary → postfix (`.field`, `[i]`) → comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`) → sequencing (`;`)
- Record disambiguation: type uses `:` (`{ name: String }`), expr uses `=` (`{ name = "John" }`), update uses `|` (`{ r | name = "Matt" }`)
- String interpolation: backtick ``expr`` evaluates JavaScript expressions inside strings via boa_engine
- Backtick interpolation `` `expr` `` in string literals: JavaScript expressions evaluated by boa_engine at runtime
- `js <code>` captures everything until newline or `;`; code is evaluated by boa_engine at runtime
- `js { ... }` multi-line JS block: code between braces is evaluated as a single JS program
- `eval wf(args)` evaluates a workflow value (first-class workflow with arrow type)
- `tool`/`agent` expressions support `as "principal"` clause for Cedar policy enforcement
- String interpolation: `` `expr` `` evaluates JS expressions inside strings (backtick-only, no curly-brace interpolation)

### Bidirectional Type Checking (syntax::check module)

- **Two modes**: `infer(env, expr) → Type` (synthesis) and `check(env, expr, expected)` (checking with subsumption)
- **Tool oracle**: `tool` prompts can return any type when checked (`let x: [Task] = tool "..."`). `ask`/`agent` always return `String`. `say` returns `()`.
- **Tool requires annotation**: `let x = tool "..."` is a type error — tool bindings must have a type annotation (e.g., `let x: String = tool "..."`)
- **Gradual schema typing**: `let schema: Schema = tool "..."` produces a schema; `let x: schema = tool "..."` type-checks `x` against the generated schema at runtime
- **Bidirectional conditions**: `if (tool "done?") { }` checks tool against `Bool`
- **Record subtyping**: width (`{a,b} ≤ {a}`), depth (covariant fields), permutation (field order irrelevant — set-of-fields)
- **Array/Async covariance**, arrow contravariance in arg / covariance in return
- **Deep type resolution**: `Named("Foo")` is recursively expanded through type declarations
- **Workflow typing**: `workflow f(a: A, b: B) -> R` gets curried arrow type `(A -> (B -> R))`; body checked `≤ R`
- **`TypeError`**: variants with `thiserror::Error`, all carrying `syntax::Span` for precise error reporting
- **Two-pass `check_program`**: collect type + workflow declarations, then check each workflow body

### JavaScript Interop

`js <expr>` evaluates JavaScript inline via `boa_engine`:
- JS code captures everything until the next newline or `;`
- `js { ... }` block syntax evaluates multi-line JS as a single program
- All HADL variables in scope are injected into the JS global context
- Results are automatically converted back to HADL values (numbers, strings, booleans, arrays, objects)
- JS errors are wrapped in `InterpreterError::JsError`

```hadl
let x: Number = js 2 + 3
let greeting: String = js "Hello, " + name + "!"
let result: Number = js {
    let sum = x + y;
    sum * 2
}
```

### Pragmas

File-level directives that appear before declarations:

- `@policy "path/to/policy.json"` — loads a Cedar policy file for runtime authorization
  - Path is resolved relative to the `.hadl` file's directory
  - CLI `--policy` flag overrides the pragma if both are specified
  - Policy is used by `check_policy()` before every tool/agent call
- `@retries N` — sets the maximum number of self-healing retries for gradual schema typing errors (default: 3)

```hadl
@policy "permissions-policy.json"
@retries 5

workflow demo() -> String {
    let result: String = tool "Query data" as "db_admin"
    result
}
```

### Error Handling

- `types::RuntimeError` for runtime failures, `types::ValidationError` for schema validation
- `runtime::InterpreterError` wraps `RuntimeError` with interpreter-specific variants (UndefinedVariable, PolicyViolation, JsError, etc.)
- All errors derive `thiserror::Error`

### Async Runtime

- Tokio async throughout; `#[tokio::main]` in CLI
- `InputProvider` trait is async for TUI integration
- `Interpreter::eval()` returns `Pin<Box<dyn Future>>` for recursive async evaluation
- The interpreter emits `RuntimeEvent`s through an unbounded channel for dashboard consumption

### Testing Patterns

- Pest parser tests in `syntax/src/pest_parse.rs`: parse source strings with `parse_program()` and verify AST structure
- Runtime integration tests in `runtime/tests/`: end-to-end `.hadl` source → parse → interpret
- Schema tests in `types/tests/`: subtyping laws, validation, JSON↔SchemaType conversion, diagnostics
- Property-based tests via `proptest` in `types/tests/schema_subtyping.rs` for subtyping invariants (reflexivity, transitivity, antisymmetry)
- Test input provider: `MockInput(Vec<String>)` struct defined locally in runtime test files, implements `InputProvider`
