# HADL Examples

Example workflows demonstrating the HADL language.

## Running Examples

```bash
# Install the CLI
cargo install --path cli

# Run a specific example
hadl examples/hello.hadl

# Run with TUI dashboard
hadl examples/hello.hadl --tui

# Run with Copilot SDK for real LLM calls
hadl examples/hello.hadl --copilot

# Run a workflow with parameters
hadl examples/policy_demo.hadl --arg file_path="/src/main.rs"
```

## Examples

| File | Description |
|------|-------------|
| `hello.hadl` | Greeting agent — simplest possible workflow |
| `schema.hadl` | Interactive JSON schema builder with `var`/`while` feedback loop |
| `architect.hadl` | Meta-workflow that generates and iterates on HADL workflows |
| `parallel.hadl` | Multiple tool calls demonstrating typed results |
| `loop_demo.hadl` | Text transformation with mutable loop control |
| `policy_demo.hadl` | File analysis with typed params — run with `--arg file_path="/path"` |
| `code_review.hadl` | Code review agent — reviews diff file-by-file with `for`/records |
| `research.hadl` | Research agent — search + iterative synthesis |
| `planner.hadl` | Task planner — subtask breakdown with approval and record updates |
| `ralph.hadl` | Agentic coding loop — plan requirements then pop/implement/push |
| `js_demo.hadl` | JavaScript interop — `js` expressions with access to HADL variables |
| `live_demo.hadl` | Interactive live demo with mutable state and `js` arithmetic |
| `permissions.hadl` | Cedar policy enforcement with `@policy` pragma and `as` clauses |

## DSL Syntax

Programs are standalone `.hadl` files with `workflow` declarations:

```hadl
workflow hello() -> String {
    let name = user "What is your name?"
    let greeting: String = tool "Generate a greeting for {name}"
    user "Here you go: {greeting}"
}
```

Use `@policy` to embed Cedar policy enforcement:

```hadl
@policy "permissions-policy.json"

workflow permissions_demo() -> String {
    let result: String = tool "Query data" as "db_admin"
    result
}
```

See the main README for the full language reference.
