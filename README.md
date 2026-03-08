# HADL - Hierarchical Agent Dataflow Language

A runtime system for executing agentic programs written in a human-readable DSL, compiled to directed graphs and executed on top of [copilot-sdk-rust](https://github.com/copilot-community-sdk/copilot-sdk-rust).

## Overview

HADL provides:
- **A concise Agent DSL** for writing agentic programs with type-first declarations and string interpolation
- **Graph-based compilation** — DSL programs compile to a Control Flow Graph (petgraph)
- **Three core node types**: User (prompt), Tool (Copilot SDK), Plugin (extensible)
- **Plugin system**: Dynamically add custom state types (JavaScript, Bash, etc.)
- **Strongly-typed values** with validation and subtyping at the runtime level
- **TUI Dashboard**: Real-time visualization with ratatui

## Quick Start

```bash
# Build and install the CLI
cargo install --path cli

# Run with TUI dashboard
hadl tui examples/schema.hadl

# Run headless (no TUI)
hadl run examples/schema.hadl

# Run with plugins disabled
hadl run examples/schema.hadl --no-plugins
```

### Hello World

```
agent hello_world

string name = user "What is your name?"

string greeting = tool "Generate a friendly greeting for {name}"

user "Here is your greeting: {greeting}"
```

---

## Language Reference

### Block Types

Blocks are the fundamental units of work. Each block has a name and a description or action. Variables are declared with the type preceding the name. Any in-scope variable can be referenced inside a prompt string using `{variable}` interpolation — no explicit input binding is needed.

#### `user`
Prompts a human and waits for their response.
```
string name = user "What is your name?"
```

When used without an assignment (void), it simply displays a message:
```
user "Here is your greeting: {greeting}"
```

#### `tool`
Delegates a task to an LLM agent and returns structured output.
```
string summary = tool "Summarize this article: {content}"
```

#### `plugin`
Calls an external plugin by name.
```
{ temp: number, condition: string } weather = plugin weather_api
```

#### `builtin`
Performs system operations: `read`, `write`, `log`.
```
[string] data = builtin read "input.json"

builtin write "output.txt" "{content}"
```

---

### Type System

#### Primitives

| Type | Description |
|------|-------------|
| `string` | Text |
| `int` | Integer number |
| `number` | Floating-point number |
| `bool` | `true` / `false` |
| `object` | Untyped object |

#### Composites

```
[string]                              # Array of strings
{ name: string, age: int }            # Record / struct
enum("draft", "review", "done")       # Enumeration
string?                               # Optional value
[{ name: string, score: number }]     # Array of records
```

#### Custom Type Definitions

You can define named types using the `type` keyword. This is useful for complex or reused structures:

```
type birthday_result = [{ name: string, birth_year: int, known_for: string }]

type schema_output = {
  type: string,
  properties: object
}

type article_summary = { summary: string, keywords: [string] }
```

Once defined, the type name can be used anywhere a type annotation is expected:

```
birthday_result celebrities = tool "Find celebrities born on this day: {birthday}"

article_summary result = tool "Summarize this article: {content}"
```

---

### Variable Declarations

Every variable is declared with its type **before** the variable name:

```
string name = user "What is your name?"
int count = tool "Count the words in {text}"
{ summary: string, keywords: [string] } result = tool "Summarize {article}"
```

With custom types:
```
type analysis = { sentiment: string, confidence: number }

analysis result = tool "Analyze the sentiment of: {text}"
```

---

### String Interpolation

Reference any in-scope binding inside a prompt using `{name}` or `{name.field}`:

```
string name = user "What is your name?"
int score = tool "Calculate score for {name}"
user "Hello {name}, your score is {score}"
```

There are no explicit `takes` clauses. If a variable is in scope, it can be interpolated directly into any prompt string.

---

### Field Access

Use dot notation to read fields from record types (read-only):

```
{ category: string } classified = tool "Classify this input: {text}"

if classified.category == "urgent"
  ...
end
```

Fields can also be interpolated:
```
user "The category is {classified.category}"
```

---

### Control Flow

#### Sequential

Statements execute top to bottom. Each binding is available to all subsequent statements.

```
string topic = user "What topic?"
string intro = tool "Write an intro for {topic}"
bool ok = user "Does this look good? {intro}"
```

#### Conditional — `if / else / end`

```
{ category: string } classified = tool "Classify this text: {text}"

if classified.category == "code"
  string output = tool "Format as code block: {classified}"
else if classified.category == "writing"
  string output = tool "Polish the prose: {classified}"
else
  string output = tool "General cleanup: {classified}"
end
```

Supports `==` and `!=` comparators.

#### Loop — `loop / break / end`

Repeats until a break condition is met.
```
loop
  string answer = user "Enter a value (or 'done'):"
  break if answer == "done"
end
```

#### Sequential For — `for / in / end`

Iterates over a collection, one item at a time.
```
let results: [string] = for item in items
  string processed = tool "Summarize {item}"
end
```

#### Parallel For — `parallel for / in / end`

All iterations execute **simultaneously** — great for batch LLM calls.
```
let summaries: [string] = parallel for article in articles
  string summary = tool "Summarize {article}"
end
```

The result variable and its type are declared before the `parallel for` (or `for`) keyword using `let name: type = ...`. The final value of the last binding in each iteration is collected into the result array.

A minimal form without collecting results:
```
parallel for article in articles
  tool "Process {article}"
end
```

---

### CFG Compilation

The language compiles to a **Control Flow Graph**, mapping each construct to a standard CFG pattern:

| Construct | CFG Equivalent |
|-----------|----------------|
| Sequential statements | Linear chain with `then` edges |
| `if / else` | Branch node → conditional edges → merge at `end` |
| `loop / break` | Back-edge to start, exit edge at `break` |
| `for` | Sequential loop, collect at `end` |
| `parallel for` | Fan-out → parallel blocks → fan-in collect |

---

## Examples

### Schema Builder

An agent that generates a JSON schema based on user input, then loops for feedback until the user approves it.

```
agent schema_builder

loop
  string request = user "What data schema are we building today?"

  object schema = tool "Create a JSON schema for the user's data structure. The schema MUST include 'type' and 'properties' fields defining each field's name and type. Request: {request}"

  string feedback = user "Does this look ok? (yes to confirm, or provide feedback) {schema}"

  break if feedback == "yes"
end
```

### Birthday Celebrity Finder

An agent that finds celebrities sharing a birthday with the user, then loops to let them try other dates.

```
agent birthday_finder

type celebrity = { name: string, birth_year: int, known_for: string }
type birthday_result = { date: string, celebrities: [celebrity] }

loop
  string birthday = user "Enter your birthday (e.g. March 15, January 3):"

  birthday_result results = tool "Find famous celebrities and historical figures born on the same day. Return at least 5 well-known people with their name, birth year, and what they are famous for. Birthday: {birthday}"

  string next = user "Here are celebrities who share your birthday! Want to try another date? (type a new date, or 'done' to finish) {results}"

  break if next == "done"
end
```

> `birthday` is declared inside the loop so it is re-collected from the user on every iteration. Bindings must always come from a block (`user`, `tool`, `plugin`, or `builtin`).

---

## Workspace Structure

| Crate | Description |
|-------|-------------|
| [`types`](types/) | Core types: `SchemaType`, `Value`, `State`, `Edge`, errors, events |
| [`graph`](graph/) | Graph data structure and serialization for HADL programs |
| [`runtime`](runtime/) | Execution engine with Copilot SDK integration |
| [`dashboard`](dashboard/) | Terminal UI for visualization |
| [`cli`](cli/) | Command-line interface (`hadl` binary) |
| [`plugin`](plugin/) | Plugin system: `StateTrait`, `PluginManager` |
| [`plugin-js`](plugin-js/) | JavaScript plugin (Boa engine) |
| [`plugin-bash`](plugin-bash/) | Shell/Bash plugin (tokio::process) |

---

## Plugin System

HADL supports extensible plugins for custom state execution.

### Built-in Plugins

| Plugin | Type | Description |
|--------|------|-------------|
| JavaScript | `javascript` | Execute JS via Boa engine |
| Bash | `bash` | Execute shell commands |

### Using Plugins in DSL

```
{ upper_name: string } result = plugin javascript "input.name.toUpperCase()"
```

### Creating Custom Plugins

```rust
use plugin::StateTrait;
use async_trait::async_trait;

pub struct MyPlugin;

#[async_trait]
impl StateTrait for MyPlugin {
    fn plugin_type(&self) -> &'static str { "my_plugin" }
    
    async fn eval(&self, command: &str, input: &Value, schema: &SchemaType) 
        -> Result<Value, RuntimeError> {
        // Execute and validate
    }
}
```

See [`plugin/README.md`](plugin/) for full documentation.

---

## Runtime Internals

Under the hood, HADL compiles the DSL into a directed graph and executes it using a strongly-typed runtime. The key internal types are:

**SchemaType** — A Rust ADT representing a subset of JSON Schema (draft 2020-12). Variants include `Null`, `Boolean`, `Integer`, `Number`, `String`, `Array`, `Object`, `Ref`, and `Enum`, each with optional constraints (e.g., `minimum`, `max_length`, `items`). The DSL's type annotations compile down to `SchemaType` values.

**Value** — A newtype wrapper around `serde_json::Value` that provides type-safe validation. Values flowing between nodes are validated against their declared schema at each edge.

**HasSchema Trait** — The core trait for validation and schema inference, implemented by `Value`, `SchemaType`, and `HadlGraph`:

```rust
pub trait HasSchema: Serialize + Deserialize {
    fn validate(&self, schema: &SchemaType) -> Result<(), ValidationError>;
    fn infer(&self) -> Result<SchemaType, InferenceError>;
}
```

**Subtyping** — `SchemaType` implements `PartialOrd` for structural subtyping: `Integer ≤ Number`, width subtyping on records (`{a, b} ≤ {a}`), depth subtyping covariant on properties, and array covariance.

---

## Programmatic Usage

While the DSL is the primary way to write HADL programs, you can also construct graphs directly in Rust:

```rust
use graph::{HadlGraph, Edge, SchemaType};
use types::schema::meta_schema;

let mut graph = HadlGraph::new();

let s1 = graph.add_user(
    "What data schema are we building today?",
    SchemaType::string(),
);

let s2 = graph.add_tool(
    "Create a JSON schema for the user's data structure",
    meta_schema(),
);

let s3 = graph.add_user(
    "Does this look ok? (yes to confirm, or provide feedback)",
    SchemaType::string(),
);

graph.connect(s1, s2, Edge::Ok);
graph.connect(s2, s3, Edge::Ok);
graph.connect(s3, s2, Edge::Err);  // Loop back on rejection
```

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

### Data Flow

1. **DSL Compilation**: Source `.hadl` files are parsed and compiled into a `HadlGraph` with `State` nodes and `Edge` connections
2. **Runtime Execution**: `HadlRuntime.run()` traverses the graph, executing states
3. **User States**: Call `InputProvider.prompt()` → validate → follow `Edge::Ok` / `Edge::Err`
4. **Tool States**: Create Copilot session → execute → stream `RuntimeEvent`s
5. **Dashboard Updates**: `HadlDashboard.handle_event()` updates `DashboardState`
6. **TUI Rendering**: `HadlDashboard.draw()` renders graph + reasoning + prompt

### TUI Layout

```
┌─────────────────┬─────────────────┐
│  Graph          │ Train-of-Thought│
│  (force-directed│ (scrolling log) │
│  layout, cyclic │                 │
│  supported)     │                 │
├─────────────────┴─────────────────┤
│  Interactive Prompt (full width)  │
└───────────────────────────────────┘
```

---

## Full Grammar (EBNF)

```ebnf
program         = "agent" IDENTIFIER type_def* statement* ;
type_def        = "type" IDENTIFIER "=" type_expr ;
statement       = binding | void_block | if_stmt | loop_stmt
                | for_stmt | parallel_stmt ;
binding         = type_expr IDENTIFIER "=" block_expr ;
block_expr      = block_type STRING ;
block_type      = "user" | "tool" | "plugin" | "builtin" ;
void_block      = block_type STRING ;
if_stmt         = "if" condition statement*
                  ("else" "if" condition statement*)*
                  ("else" statement*)? "end" ;
loop_stmt       = "loop" statement* "break" "if" condition "end" ;
for_stmt        = "let" IDENTIFIER ":" type_expr "=" "for" IDENTIFIER "in" IDENTIFIER
                  statement* "end" ;
parallel_stmt   = "let" IDENTIFIER ":" type_expr "=" "parallel" "for" IDENTIFIER "in" IDENTIFIER
                  statement* "end" ;
condition       = IDENTIFIER ("." IDENTIFIER)? ("==" | "!=") (STRING | "true" | "false") ;
type_expr       = primitive | IDENTIFIER | "[" type_expr "]" | record
                | enum_type | type_expr "?" ;
primitive       = "string" | "int" | "number" | "bool" | "object" ;
record          = "{" field ("," field)* "}" ;
field           = IDENTIFIER ":" type_expr ;
enum_type       = "enum" "(" STRING ("," STRING)* ")" ;
IDENTIFIER      = [a-z][a-z0-9_]* ;
STRING          = '"' [^"]* '"' ;
ACTION          = "read" | "write" | "log" ;
```

---

## Testing

```bash
# Run all tests
cargo test

# Run with coverage
cargo tarpaulin --out Html
```

## Dependencies

- **petgraph** — Graph data structure
- **ratatui** — Terminal UI framework
- **ascii-petgraph** — ASCII graph rendering
- **copilot-sdk** — Copilot integration
- **serde / serde_json** — JSON serialization
- **tokio** — Async runtime
- **thiserror** — Error handling
- **codespan-reporting** — Diagnostic reporting

## License

MIT