# HADL - Hierarchical Agent Dataflow Language

A runtime system for executing agentic programs written in a human-readable DSL, compiled to directed graphs and executed on top of [copilot-sdk-rust](https://github.com/copilot-community-sdk/copilot-sdk-rust).

## Overview

HADL provides:
- **An expression-based Agent DSL** embedded in Rust via proc-macro (`hadl!`)
- **Typed workflows** as first-class functions with parameters and return types
- **Three prompt types**: `user` (human), `tool` (LLM tool call), `agent` (LLM agent)
- **Async/await** for concurrent task execution
- **Graph-based compilation** — programs compile to a Control Flow Graph (petgraph)
- **Plugin system**: Dynamically add custom state types (JavaScript, Bash, etc.)
- **Strongly-typed values** with validation and subtyping at the runtime level
- **TUI Dashboard**: Real-time visualization with ratatui

## Quick Start

```bash
# Build and install the CLI
cargo install --path cli

# Run with TUI dashboard (currently loads JSON graph files)
hadl tui path/to/graph.json

# Run headless (no TUI)
hadl run path/to/graph.json

# Build eDSL examples (parse-only until codegen is implemented)
cargo build --examples -p runtime
```

### Hello World

```rust
use parser::hadl;

fn main() {
    hadl! {
        workflow hello() -> String {
            let name = user "What is your name?"
            tool "Generate a friendly greeting for {name}"
        }
    }
}
```

---

## Language Reference

### Workflows

Workflows are typed functions — the top-level unit of computation:

```
workflow greet(name: String) -> String {
    let greeting: String = tool "Hello {name}, how are you?"
    user "Your greeting: {greeting}"
}
```

A workflow declares parameters with types, a return type, and a body expression.

### Type Declarations

Define named types for reuse:

```
type Person = { name: String, age: Size }
type Analysis = { filename: String, line_count: Size, summary: String }
```

### Prompt Expressions

The three core expression types that interact with users and LLMs:

#### `user`
Prompts a human and returns their response.
```
user "What is your name?"
```

#### `tool`
Delegates a task to an LLM tool call.
```
tool "Summarize this article: {content}"
```

#### `agent`
Invokes an LLM agent for complex reasoning.
```
agent "Classify this input: {text}"
```

### Type System

#### Primitives

| Type | Description |
|------|-------------|
| `String` | Text |
| `Size` | Non-negative integer (≥ 0) |
| `Bool` | `true` / `false` |
| `Schema` | JSON Schema value |

#### Composites

```
[String]                              // Array of strings
{ name: String, age: Size }           // Record / struct
Async<String>                         // Async handle
(String -> Bool)                      // Arrow type (workflow type)
Person                                // Named type reference
```

### Expressions

Everything in HADL is an expression with a value.

#### Literals

```
"hello"     // String literal
42          // Size literal
true        // Bool literal
```

#### Let Bindings

```
let name = user "What is your name?"
let name: String = user "What is your name?"    // with type annotation
```

#### Mutable Variables

```
var counter = 0                      // declare mutable
var status: Bool = true              // with type annotation
counter = tool "increment {counter}" // reassign
```

`let` creates an immutable binding. `var` creates a mutable binding that can be reassigned with `name = expr`.

#### Sequencing

Newlines separate expressions. `;` can also be used as an explicit separator (e.g. on the same line).

```
let x = user "Name?"
let y: String = tool "Greet {x}"
user "Done: {y}"

// same-line separation needs ;
let a = user "A" ; let b: String = tool "B"
```

#### Control Flow

```
// Conditional (else is optional)
if (category == "urgent") {
    tool "Handle urgent: {item}"
} else {
    tool "Handle normal: {item}"
}

// If without else (side-effect only)
if (retry) {
    user "Retrying..."
}

// While loop
while (answer != "done") {
    let answer = user "Enter a value (or 'done'):"
}

// For loop
for item in items {
    tool "Process {item}"
}
```

#### Async / Await

```
let handle = async tool "Slow computation" ;
// ... do other work ...
await handle
```

#### Data Constructors

```
// Record
{ name = "John", age = 42 }

// Record update
{ person | name = "Matt" }

// Array
[1, 2, 3]

// Empty array
[]
```

#### Operators

```
x == "done"       // Equality
x != "done"       // Inequality
person.name       // Field access
arr[0]            // Indexing
arr[0].name       // Chained access
(user "hi")       // Parenthesized grouping
```

### Rust Antiquotation

Embed Rust expressions in prompt positions using `#`:

```rust
let prompt = "What is your name?";

hadl! {
    workflow demo() -> String {
        let name = user #prompt                                  // variable
        let resp: String = tool #make_description(&name)         // function call
        tool #(format!("Say goodbye to {}", "world"))            // complex expression
    }
}
```

After `#`, `syn::Expr` greedily parses a full Rust expression. For complex expressions with commas, wrap in parentheses: `#(expr)`.

### String Interpolation

Reference any in-scope variable inside a prompt using `{name}`:

```
let name = user "What is your name?" ;
tool "Generate a greeting for {name}"
```

---

## Examples

### Schema Builder

```rust
hadl! {
    workflow schema_builder() -> Schema {
        var request = user "What data schema are we building today?";
        var retry: Bool = true;
        while (retry) {
            let schema: Schema = tool "Create a JSON schema for: {request}";
            request = user "Does this schema look ok? Provide feedback:\n{schema}";
            retry = tool "convert {request} to Bool";
            if (retry) {
                user "Apologies, retrying..."
            }
        }
    }
}
```

### Parallel Tasks

```rust
hadl! {
    workflow parallel_demo() -> Size {
        let x = user "Enter a number:"
        let doubled = async tool "Compute {x} * 2"
        let shifted = async tool "Compute {x} + 10"
        let d = await doubled
        let s = await shifted
        tool "Compute {d} + {s}"
    }
}
```

### With Type Definitions

```rust
hadl! {
    type Analysis = { filename: String, line_count: Size, summary: String }

    workflow analyze(file_path: String) -> Analysis {
        tool "Analyze file at {file_path}: report filename, line count, and summary"
    }
}
```

---

## Full Grammar (EBNF)

```ebnf
program           = declaration* ;
declaration       = workflow_decl | type_decl ;

type_decl         = "type" IDENTIFIER "=" type ;

workflow_decl     = "workflow" IDENTIFIER "(" params? ")" "->" type "{" expr "}" ;
params            = param ("," param)* ;
param             = IDENTIFIER ":" type ;

type              = "String" | "Size" | "Bool" | "Schema"
                  | "[" type "]"
                  | "Async" "<" type ">"
                  | "(" type "->" type ")"
                  | "{" field ("," field)* "}"
                  | IDENTIFIER ;

field             = IDENTIFIER ":" type ;

expr              = let_expr
                  | var_expr
                  | assign_expr
                  | for_expr
                  | while_expr
                  | if_expr
                  | "async" expr
                  | "await" expr
                  | record_expr
                  | record_update
                  | array_expr
                  | "(" expr ")"
                  | "user" PROMPT
                  | "tool" PROMPT
                  | "agent" PROMPT
                  | expr "==" expr
                  | expr "!=" expr
                  | expr "[" expr "]"
                  | expr "." IDENTIFIER
                  | STRING | SIZE_LIT | BOOL_LIT
                  | IDENTIFIER
                  | expr (";" | NEWLINE) expr ;   (* newlines serve as implicit ";" *)

let_expr          = "let" IDENTIFIER (":" type)? "=" expr ;
var_expr          = "var" IDENTIFIER (":" type)? "=" expr ;
assign_expr       = IDENTIFIER "=" expr ;
for_expr          = "for" IDENTIFIER "in" expr "{" expr "}" ;
while_expr        = "while" "(" expr ")" "{" expr "}" ;
if_expr           = "if" "(" expr ")" "{" expr "}" ("else" "{" expr "}")? ;
record_expr       = "{" field_init ("," field_init)* "}" ;
record_update     = "{" expr "|" field_init ("," field_init)* "}" ;
field_init        = IDENTIFIER "=" expr ;
array_expr        = "[" (expr ("," expr)*)? "]" ;

PROMPT            = STRING | "#" EXPR ;
STRING            = '"' [^"]* '"' ;
SIZE_LIT          = [0-9]+ ;
BOOL_LIT          = "true" | "false" ;
IDENTIFIER        = [a-zA-Z_][a-zA-Z0-9_]* ;
EXPR              = <any valid Rust expression> ;
```

---

## Workspace Structure

| Crate | Description |
|-------|-------------|
| [`types`](types/) | Core types: `SchemaType`, `Value`, `State`, `Edge`, errors, events |
| [`graph`](graph/) | Graph data structure and serialization for HADL programs |
| [`syntax`](syntax/) | AST types and `syn`-based parsing for the eDSL |
| [`parser`](parser/) | Proc-macro crate exporting the `hadl!` macro |
| [`runtime`](runtime/) | Execution engine with Copilot SDK integration |
| [`dashboard`](dashboard/) | Terminal UI for visualization |
| [`cli`](cli/) | Command-line interface (`hadl` binary) |
| [`plugin`](plugin/) | Plugin system: `StateTrait`, `PluginManager` |
| [`plugin-js`](plugin-js/) | JavaScript plugin (Boa engine) |
| [`plugin-bash`](plugin-bash/) | Shell/Bash plugin (tokio::process) |
| [`policy`](policy/) | Cedar-based authorization and data lineage |

---

## Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                           cli                                   │
│  ┌─────────────────┐    ┌──────────────────┐                    │
│  │ TuiInputProvider│◄───│ HadlRuntime      │                    │
│  │ (impl InputProv)│    │                  │                    │
│  └────────┬────────┘    │ ┌──────────────┐ │                    │
│           │             │ │ HadlGraph    │ │                    │
│   channels│             │ │ ┌──────────┐ │ │                    │
│           ▼             │ │ │State enum│ │ │                    │
│  ┌─────────────────┐    │ │ │User/Tool │ │ │ ──RuntimeEvent──►  │
│  │ HadlDashboard   │◄───┼─┤ └──────────┘ │ │                    │
│  │                 │    │ │ ┌──────────┐ │ │                    │
│  │ ┌─────────────┐ │    │ │ │Edge enum │ │ │                    │
│  │ │DashboardStte│ |    │ │ │ Ok/Err   │ │ │                    │
│  │ └─────────────┘ │    │ │ └──────────┘ │ │                    │
│  └─────────────────┘    │ └──────────────┘ │                    │
│                         └──────────────────┘                    │
│                                  │                              │
│                                  ▼                              │
│                         ┌──────────────────┐                    │
│                         │ Copilot SDK      │                    │
│                         │ (Client, Session)│                    │
│                         └──────────────────┘                    │
└─────────────────────────────────────────────────────────────────┘
```

---

## Testing

```bash
# Run all tests
cargo test

# Run tests for a specific crate
cargo test -p syntax

# Build examples
cargo build --examples -p runtime
```

## License

MIT
