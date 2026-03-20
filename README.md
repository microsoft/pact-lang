# HADL - Hierarchical Agent Dataflow Language

A runtime system for executing agentic programs written in a human-readable DSL, interpreted via a tree-walking AST interpreter built on [copilot-sdk-rust](https://github.com/copilot-community-sdk/copilot-sdk-rust).

## Overview

HADL provides:
- **A standalone Agent DSL** with `.hadl` source files parsed by a pest PEG grammar
- **Typed workflows** as first-class functions with parameters and return types
- **Three prompt types**: `user` (human), `tool` (LLM tool call), `agent` (LLM agent)
- **JavaScript interop** — `js <expr>` evaluates JavaScript via `boa_engine` with access to HADL variables
- **Bidirectional type checking** at load time before interpretation
- **Cedar-based authorization** — runtime policy enforcement for tool/agent calls
- **`@policy` pragma** — embed Cedar policy path directly in `.hadl` source files
- **Strongly-typed values** with validation and subtyping at the runtime level
- **TUI Dashboard**: Real-time event-driven visualization with ratatui

## Quick Start

```bash
# Build and install the CLI
cargo install --path cli

# Run a HADL program
hadl examples/hello.hadl

# Run with TUI dashboard
hadl examples/hello.hadl --tui

# Run with Copilot SDK backend and Cedar policy enforcement
hadl examples/hello.hadl --copilot --policy permissions-policy.json
```

### Hello World

```hadl
workflow hello() -> String {
    let name = user "What is your name?"
    let greeting: String = tool "Generate a warm, personalized greeting for {name}"
    user "Here you go: {greeting}"
}
```

Save as `hello.hadl` and run:
```bash
hadl hello.hadl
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

#### JavaScript Expressions

Evaluate JavaScript inline via `boa_engine`. All HADL variables in scope are available in the JS context:

```
let x: Size = js 2 + 3
let greeting: String = js "Hello, " + name + "!"
let result: Size = js x * 10
```

`js` captures everything until the next newline or `;`. The result is converted back to a HADL value.

### Pragmas

Pragmas are file-level directives that appear before any declarations.

#### `@policy`

Load a Cedar policy file for runtime authorization:

```
@policy "permissions-policy.json"

workflow demo() -> String {
    let result: String = tool "Query data" as "db_admin"
    result
}
```

The policy path is resolved relative to the `.hadl` file's directory. The CLI `--policy` flag overrides the pragma if both are specified.

### String Interpolation

Reference any in-scope variable inside a prompt using `{name}`:

```
let name = user "What is your name?" ;
tool "Generate a greeting for {name}"
```

---

## Examples

### Schema Builder

```hadl
workflow schema_builder() -> Schema {
    var request = user "What data schema are we building today?"
    var retry: Bool = true
    while (retry) {
        let schema: Schema = tool "Create a JSON schema for: {request}"
        request = user "Does this schema look ok? Provide feedback:\n{schema}"
        retry = tool "convert {request} to Bool"
        if (retry) {
            user "Apologies, retrying..."
        }
    }
}
```

### JavaScript Interop

```hadl
workflow js_demo() -> Size {
    let x: Size = js 2 + 3
    let name = user "What is your name?"
    let greeting: String = js "Hello, " + name + "!"
    user "JS says: {greeting}"
    let result: Size = js x * 10
    result
}
```

### With Type Definitions

```hadl
type Analysis = { filename: String, line_count: Size, summary: String }

workflow analyze(file_path: String) -> Analysis {
    tool "Analyze file at {file_path}: report filename, line count, and summary"
}
```

---

## Full Grammar (EBNF)

```ebnf
program           = pragma* declaration* ;
pragma            = "@" pragma_kind ;
pragma_kind       = "policy" STRING ;

declaration       = workflow_decl | type_decl ;

type_decl         = "type" IDENTIFIER "=" type ;

workflow_decl     = "workflow" IDENTIFIER "(" params? ")" "->" type "{" expr_seq "}" ;
params            = param ("," param)* ;
param             = IDENTIFIER ":" type ;

type              = "String" | "Size" | "Bool" | "Schema"
                  | "[" type "]"
                  | "(" type "->" type ")"
                  | "{" field ("," field)* "}"
                  | IDENTIFIER ;

field             = IDENTIFIER ":" type ;

expr_seq          = expr ((NEWLINE | ";") expr)* ;

expr              = expr_primary (cmp_op expr_primary)? ;
cmp_op            = "==" | "!=" | "<" | "<=" | ">" | ">=" ;

expr_primary      = expr_atom postfix* ;
postfix           = "." IDENTIFIER | "[" expr "]" ;

expr_atom         = let_expr
                  | var_expr
                  | for_expr
                  | while_expr
                  | if_expr
                  | js_expr
                  | "user" STRING
                  | "tool" STRING as_clause?
                  | "agent" STRING as_clause?
                  | record_update
                  | record_expr
                  | array_expr
                  | "(" expr ")"
                  | STRING | SIZE_LIT | BOOL_LIT
                  | IDENTIFIER "=" expr        (* assignment *)
                  | IDENTIFIER ;               (* variable reference *)

let_expr          = "let" IDENTIFIER (":" type)? "=" expr ;
var_expr          = "var" IDENTIFIER (":" type)? "=" expr ;
for_expr          = "for" IDENTIFIER "in" expr "{" expr_seq "}" ;
while_expr        = "while" "(" expr ")" "{" expr_seq "}" ;
if_expr           = "if" "(" expr ")" "{" expr_seq "}" ("else" "{" expr_seq "}")? ;
js_expr           = "js" JS_CODE ;
as_clause         = "as" STRING ;
record_expr       = "{" field_init ("," field_init)* "}" ;
record_update     = "{" expr "|" field_init ("," field_init)* "}" ;
field_init        = IDENTIFIER "=" expr ;
array_expr        = "[" (expr ("," expr)*)? "]" ;

STRING            = '"' [^"]* '"' ;
SIZE_LIT          = [0-9]+ ;
BOOL_LIT          = "true" | "false" ;
IDENTIFIER        = [a-zA-Z_][a-zA-Z0-9_]* ;
JS_CODE           = <characters until newline or ";">  ;
```

---

## Workspace Structure

| Crate | Description |
|-------|-------------|
| [`types`](types/) | Core types: `SchemaType`, `Value`, `RuntimeEvent`, errors |
| [`syntax`](syntax/) | AST types and pest PEG grammar for `.hadl` files |
| [`typecheck`](typecheck/) | Bidirectional type checker |
| [`policy`](policy/) | Cedar-based runtime authorization for workflows |
| [`runtime`](runtime/) | Tree-walking AST interpreter with Copilot SDK and boa_engine JS |
| [`dashboard`](dashboard/) | Event-driven TUI visualization with ratatui |
| [`cli`](cli/) | Command-line interface (`hadl` binary) |

---

## Architecture

The CLI reads `.hadl` source files, parses them with the pest PEG grammar, type-checks the AST, then interprets it via the tree-walking interpreter.

```
┌──────────────────────────────────────────────────────────────────┐
│                            cli                                    │
│  ┌─────────────────┐    ┌───────────────────────┐                 │
│  │ TuiInputProvider│◄───│ Interpreter<I>        │                 │
│  │ (impl InputProv)│    │                       │                 │
│  └────────┬────────┘    │  syntax::Program (AST)│                 │
│           │             │  ┌───────────────────┐│                 │
│   channels│             │  │ InterpreterContext ││                 │
│           ▼             │  │  · InputProvider   ││──RuntimeEvent─► │
│  ┌─────────────────┐    │  │  · CopilotClient  ││                 │
│  │ HadlDashboard   │◄───┤  │  · CedarValidator ││                 │
│  │ (event log +    │    │  │  · event_tx       ││                 │
│  │  input prompt)  │    │  └───────────────────┘│                 │
│  └─────────────────┘    └───────────┬───────────┘                 │
│                                     │                             │
│                                     ▼                             │
│                          ┌──────────────────┐                     │
│                          │ Copilot SDK      │                     │
│                          │ (tool/agent call)│                     │
│                          └──────────────────┘                     │
└──────────────────────────────────────────────────────────────────┘
```

---

## Testing

```bash
# Run all tests
cargo test

# Run tests for a specific crate
cargo test -p syntax

# Run a HADL example
hadl examples/hello.hadl
```

## License

MIT
