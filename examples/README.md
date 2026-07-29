# Pact Examples

Example workflows demonstrating the Pact language.

## Running Examples

```bash
# Install the CLI
cargo install --path cli

# Run a specific example
pact examples/hello.pact

# Run with TUI dashboard
pact examples/hello.pact --tui

# Run with Copilot SDK for real LLM calls
pact examples/hello.pact --copilot

# Run a workflow with parameters
pact examples/policy_demo.pact --arg file_path="/src/main.rs"
```

## Examples

| File | Description |
|------|-------------|
| `hello.pact` | Greeting agent — simplest possible workflow |
| `schema.pact` | Interactive JSON schema builder with `var`/`while` feedback loop |
| `architect.pact` | Meta-workflow that generates and iterates on Pact workflows |
| `parallel.pact` | Multiple tool calls demonstrating typed results |
| `loop_demo.pact` | Text transformation with mutable loop control |
| `policy_demo.pact` | File analysis with typed params — run with `--arg file_path="/path"` |
| `code_review.pact` | Code review agent — reviews diff file-by-file with `for`/records |
| `research.pact` | Research agent — search + iterative synthesis |
| `planner.pact` | Task planner — subtask breakdown with approval and record updates |
| `ralph.pact` | Agentic coding loop — plan requirements then pop/implement/push |
| `js_demo.pact` | JavaScript interop — `js` expressions with access to Pact variables |
| `live_demo.pact` | Interactive live demo with mutable state and `js` arithmetic |
| `permissions.pact` | Cedar policy enforcement with `@policy` pragma and `as` clauses |
| `booking.pact` | Hotel booking — **gradual schema typing** + `@retries` self-healing |
| `car_advisor.pact` | Car recommendation — **workflow generation** + `eval` |
| `library.pact` | Library catalog — **nested schema** + for loop over schema-typed array |
| `vacation.pact` | Budget planner — **JS interop** for arithmetic + backtick interpolation |
| `data_access.pact` | Sensitive data — **policy enforcement** with analyst/auditor principals |
| `schema_demo.pact` | Schema typing demo — schema mutation + re-typechecking |

## DSL Syntax

Programs are standalone `.pact` files with `workflow` declarations:

```pact
workflow hello() -> String {
    let name = ask "What is your name?"
    let greeting: String = tool "Generate a greeting for `name`"
    say "Here you go: `greeting`"
}
```

Use `@policy` to embed Cedar policy enforcement:

```pact
@policy "permissions-policy.json"

workflow permissions_demo() -> String {
    let result: String = tool "Query data" as "db_admin"
    result
}
```

See the main README for the full language reference.
