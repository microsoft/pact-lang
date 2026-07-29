# Pact - Lazy Validation and Self-Healing for Agentic Programs

A typed DSL for agentic programs. Programs are `.pact` files interpreted by a tree-walking AST interpreter with LLM gen calls via [copilot-sdk-rust](https://github.com/copilot-community-sdk/copilot-sdk-rust).

## Quick Start

```bash
cargo install --path cli          # Install the CLI
pact examples/hello.pact          # Run a program
pact examples/hello.pact --tui    # Run with TUI dashboard
pact examples/hello.pact --copilot  # Run with real LLM calls
```

## Language Features

### Workflows & Types

```pact
type Person = { name: String, age: Number }   // stored as Schema + JS constructor

workflow greet(name: String) -> String {
    let greeting: String = gen "Generate a greeting for `name`"
    say "Here you go: `greeting`"
}
```

Primitives: `String`, `Number`, `Bool`, `Schema`. Composites: `(A -> B)` arrow types. Structured data uses JavaScript objects/arrays via `js`.

### Prompts

Four ways to interact with users and LLMs:

```pact
let name = ask "What is your name?"                      // Human input
say "Hello, `name`!"                                     // Output to user (non-blocking)
let result: String = gen "Summarize: `text`"            // LLM gen call
let analysis: String = gen "Classify: `data`" as "analyst"  // Named principal
```

### Control Flow

```pact
if (x == "yes") { gen "proceed" } else { gen "cancel" }
while (active) { active = gen "check status" }
for item in items { say "Processing `item`" }
```

### JavaScript Interop

All arithmetic and computation is done through embedded JS via `boa_engine`:

```pact
let x: Number = js 2 + 3                  // Inline JS
let total: Number = js remaining - cost    // Pact vars accessible in JS
let result: Number = js {                  // Multi-line JS block
    let factor = x * 2;
    factor + 10
}
```

### String Interpolation

`` `expr` `` inside strings evaluates JavaScript expressions via boa_engine:

```pact
say "Hello `person.name`, age `person.age`"
say "Item: `items[0]`"
say "Total: `price * quantity`"
```

### Gradual Schema Typing

Schemas generated at runtime become concrete types. The interpreter re-typechecks remaining code and self-heals on errors:

```pact
@retries 3

let schema: Schema = gen "Generate a user schema with name and email"
let person: schema = gen "Generate a user named Alice"
say "Name: `person.name`"   // JS field access, validated against generated schema
```

### First-Class Workflows

Workflows are values with arrow types. `eval` calls a generated workflow:

```pact
let scorer: (String -> Number) = gen "Create a scoring workflow"
let score: Number = eval scorer("item description")
```

### Policy Enforcement

Cedar-based authorization with principal-scoped gen calls:

```pact
@policy "policy.json"

let public: String = gen "Query public stats" as "analyst"
let secret: String = gen "Query salary data" as "analyst"   // BLOCKED by policy
```

## Examples

```bash
pact examples/hello.pact                                    # Simplest workflow
pact examples/booking.pact --copilot                        # Schema typing + self-healing
pact examples/car_advisor.pact --copilot                    # Workflow generation + eval
pact examples/library.pact --copilot                        # Nested schema + for loop
pact examples/vacation.pact --copilot                       # JS budget tracking
pact examples/data_access.pact                              # Policy enforcement
pact examples/policy_demo.pact --arg file_path="/src/main.rs"  # Typed parameters
```

| Example | Feature Exercised |
|---------|-------------------|
| `hello.pact` | Basic workflow — ask + gen + interpolation |
| `schema.pact` | Mutable vars, while loop, Schema type |
| `booking.pact` | **Gradual schema typing** + `@retries` self-healing |
| `car_advisor.pact` | **Workflow generation** + `eval` |
| `library.pact` | **Nested schema** + for loop over typed array |
| `vacation.pact` | **JS interop** — arithmetic + backtick interpolation |
| `data_access.pact` | **Policy enforcement** — analyst/auditor principals |
| `permissions.pact` | `@policy` pragma + `as` clauses |
| `js_demo.pact` | JS expressions + variable access |
| `schema_demo.pact` | Schema mutation + re-typechecking |
| `architect.pact` | Meta-workflow generation loop |
| `code_review.pact` | For loop + JS data |
| `research.pact` | Parallel search + synthesis |
| `planner.pact` | Subtask planning with JS objects |

See [`examples/README.md`](examples/README.md) for the full list.

## CLI Reference

```
pact <program.pact> [options]

Options:
  --tui              Run with interactive TUI dashboard
  --copilot          Connect to Copilot SDK for real LLM calls
  --policy <file>    Load Cedar policy JSON (overrides @policy pragma)
  --arg name=value   Pass workflow parameter (repeatable, JSON values)
  --no-typecheck     Skip type checking
```

## Pragmas

```pact
@policy "path/to/policy.json"   // Cedar policy file (relative to .pact file)
@retries 5                      // Max self-healing retries (default: 3)
```

## Architecture

```
.pact file → pest parser → AST → type checker → interpreter
                                                    ├─ user prompts (stdin/TUI)
                                                    ├─ gen/agent calls (Copilot SDK)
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
| `cli` | `pact` binary |

## Build & Test

```bash
cargo build                     # Build everything
cargo test                      # Run all 388 tests
cargo test -p syntax            # Test parser + type checker
cargo test -p runtime           # Test interpreter
pact examples/hello.pact        # Run an example
```

## License

MIT
