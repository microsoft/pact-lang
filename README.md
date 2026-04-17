# HADL — Hierarchical Agent Dataflow Language

A typed DSL for agentic programs. Programs are `.hadl` files interpreted by a tree-walking AST interpreter with LLM tool calls via [copilot-sdk-rust](https://github.com/copilot-community-sdk/copilot-sdk-rust).

## Quick Start

```bash
cargo install --path cli          # Install the CLI
hadl examples/hello.hadl          # Run a program
hadl examples/hello.hadl --tui    # Run with TUI dashboard
hadl examples/hello.hadl --copilot  # Run with real LLM calls
```

## Language Features

### Workflows & Types

```hadl
type Person = { name: String, age: Number }   // stored as Schema + JS constructor

workflow greet(name: String) -> String {
    let greeting: String = tool "Generate a greeting for `name`"
    say "Here you go: `greeting`"
}
```

Primitives: `String`, `Number`, `Bool`, `Schema`. Composites: `(A -> B)` arrow types. Structured data uses JavaScript objects/arrays via `js`.

### Prompts

Four ways to interact with users and LLMs:

```hadl
let name = ask "What is your name?"                      // Human input
say "Hello, `name`!"                                     // Output to user (non-blocking)
let result: String = tool "Summarize: `text`"            // LLM tool call
let analysis: String = tool "Classify: `data`" as "analyst"  // Named principal
```

### Control Flow

```hadl
if (x == "yes") { tool "proceed" } else { tool "cancel" }
while (active) { active = tool "check status" }
for item in items { say "Processing `item`" }
```

### JavaScript Interop

All arithmetic and computation is done through embedded JS via `boa_engine`:

```hadl
let x: Number = js 2 + 3                  // Inline JS
let total: Number = js remaining - cost    // HADL vars accessible in JS
let result: Number = js {                  // Multi-line JS block
    let factor = x * 2;
    factor + 10
}
```

### String Interpolation

`` `expr` `` inside strings evaluates JavaScript expressions via boa_engine:

```hadl
say "Hello `person.name`, age `person.age`"
say "Item: `items[0]`"
say "Total: `price * quantity`"
```

### Gradual Schema Typing

Schemas generated at runtime become concrete types. The interpreter re-typechecks remaining code and self-heals on errors:

```hadl
@retries 3

let schema: Schema = tool "Generate a user schema with name and email"
let person: schema = tool "Generate a user named Alice"
say "Name: `person.name`"   // JS field access, validated against generated schema
```

### First-Class Workflows

Workflows are values with arrow types. `eval` calls a generated workflow:

```hadl
let scorer: (String -> Number) = tool "Create a scoring workflow"
let score: Number = eval scorer("item description")
```

### Policy Enforcement

Cedar-based authorization with principal-scoped tool calls:

```hadl
@policy "policy.json"

let public: String = tool "Query public stats" as "analyst"
let secret: String = tool "Query salary data" as "analyst"   // BLOCKED by policy
```

## Examples

```bash
hadl examples/hello.hadl                                    # Simplest workflow
hadl examples/booking.hadl --copilot                        # Schema typing + self-healing
hadl examples/car_advisor.hadl --copilot                    # Workflow generation + eval
hadl examples/library.hadl --copilot                        # Nested schema + for loop
hadl examples/vacation.hadl --copilot                       # JS budget tracking
hadl examples/data_access.hadl                              # Policy enforcement
hadl examples/policy_demo.hadl --arg file_path="/src/main.rs"  # Typed parameters
```

| Example | Feature Exercised |
|---------|-------------------|
| `hello.hadl` | Basic workflow — user + tool + interpolation |
| `schema.hadl` | Mutable vars, while loop, Schema type |
| `booking.hadl` | **Gradual schema typing** + `@retries` self-healing |
| `car_advisor.hadl` | **Workflow generation** + `eval` |
| `library.hadl` | **Nested schema** + for loop over typed array |
| `vacation.hadl` | **JS interop** — arithmetic + backtick interpolation |
| `data_access.hadl` | **Policy enforcement** — analyst/auditor principals |
| `permissions.hadl` | `@policy` pragma + `as` clauses |
| `js_demo.hadl` | JS expressions + variable access |
| `schema_demo.hadl` | Schema mutation + re-typechecking |
| `architect.hadl` | Meta-workflow generation loop |
| `code_review.hadl` | For loop + JS data |
| `research.hadl` | Parallel search + synthesis |
| `planner.hadl` | Subtask planning with JS objects |

See [`examples/README.md`](examples/README.md) for the full list.

## CLI Reference

```
hadl <program.hadl> [options]

Options:
  --tui              Run with interactive TUI dashboard
  --copilot          Connect to Copilot SDK for real LLM calls
  --policy <file>    Load Cedar policy JSON (overrides @policy pragma)
  --arg name=value   Pass workflow parameter (repeatable, JSON values)
  --no-typecheck     Skip type checking
```

## Pragmas

```hadl
@policy "path/to/policy.json"   // Cedar policy file (relative to .hadl file)
@retries 5                      // Max self-healing retries (default: 3)
```

## Architecture

```
.hadl file → pest parser → AST → type checker → interpreter
                                                    ├─ user prompts (stdin/TUI)
                                                    ├─ tool/agent calls (Copilot SDK)
                                                    ├─ js expressions (boa_engine)
                                                    └─ policy checks (Cedar)
```

| Crate | Description |
|-------|-------------|
| `syntax` | AST, pest PEG parser, bidirectional type checker |
| `types` | `SchemaType`, `Value`, `RuntimeEvent`, errors |
| `runtime` | Tree-walking interpreter, JS engine, environment |
| `policy` | Cedar-based runtime authorization |
| `dashboard` | Event-driven TUI with ratatui |
| `cli` | `hadl` binary |

## Build & Test

```bash
cargo build                     # Build everything
cargo test                      # Run all 437 tests
cargo test -p syntax            # Test parser + type checker
cargo test -p runtime           # Test interpreter
hadl examples/hello.hadl        # Run an example
```

## License

MIT
