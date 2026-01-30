# types

Core types for the HADL workspace.

## Overview

This crate provides the foundational types used across all HADL crates: JSON Schema types, values, states, edges, events, and errors.

## Public Exports

```rust
// Main types
pub use edges::Edge;
pub use errors::{DiagnosticReporter, RuntimeError, ValidationError, find_json_path_offset};
pub use events::{Event, RuntimeEvent};
pub use has_schema::{HasSchema, InferenceError};
pub use schema::SchemaType;
pub use states::State;
pub use value::Value;
```

## Modules

| Module | Description |
|--------|-------------|
| `schema` | JSON Schema ADT (`SchemaType`), validation, and `meta_schema()` |
| `value` | Type-safe JSON value wrapper (`Value`) |
| `states` | State types (`User`, `Tool`) |
| `edges` | Edge type (`Ok`, `Err`) |
| `errors` | Error types (`ValidationError`, `RuntimeError`) |
| `events` | Runtime events (`RuntimeEvent`, `Event` trait) |
| `has_schema` | `HasSchema` trait for validation and inference |

## SchemaType

A strongly-typed ADT representing a subset of JSON Schema draft 2020-12:

```rust
pub enum SchemaType {
    Null,
    Boolean,
    Integer { minimum: Option<i64>, maximum: Option<i64> },
    Number { minimum: Option<f64>, maximum: Option<f64> },
    String { min_length: Option<u32>, max_length: Option<u32>, pattern: Option<String> },
    Array { items: Box<SchemaType>, min_items: Option<u32>, max_items: Option<u32> },
    Object { properties: HashMap<String, SchemaType>, required: Vec<String> },
    Ref,
    Enum(Vec<String>),
}
```

### Convenience Constructors

```rust
SchemaType::integer()                    // Unconstrained integer
SchemaType::integer_with(Some(0), None)  // Integer >= 0
SchemaType::string()                     // Unconstrained string
SchemaType::string_with(None, Some(100), Some(r"^\w+$".into()))
SchemaType::array(SchemaType::integer()) // Array of integers
SchemaType::object(properties)           // Object with properties
SchemaType::object_with_required(props, vec!["id".into()])
SchemaType::enum_of(vec!["a".into(), "b".into()])
```

### JSON Round-Trip

Converts to/from standard JSON Schema:

```rust
use types::SchemaType;
use serde_json::json;

// Parse from JSON
let schema: SchemaType = serde_json::from_value(json!({
    "type": "object",
    "properties": {
        "name": { "type": "string" },
        "age": { "type": "integer", "minimum": 0 }
    },
    "required": ["name"]
})).unwrap();

// Serialize to JSON
let json_value: serde_json::Value = schema.into();
```

### Subtyping

Implements `PartialOrd` for structural subtyping:

```rust
use types::SchemaType;

let int = SchemaType::integer();
let num = SchemaType::number();
assert!(int < num);  // Integer ≤ Number
```

Subtyping rules:
- `Integer ≤ Number`
- Width: `{a, b} ≤ {a}` (more properties = more specific)
- Depth: `{a: T} ≤ {a: U}` if `T ≤ U`
- Arrays: `Array<T> ≤ Array<U>` if `T ≤ U`

### Meta-Schema

Get the schema describing valid `SchemaType` objects:

```rust
use types::schema::meta_schema;

let schema = meta_schema();  // SchemaType::Object with all valid fields
```

## Value

A newtype wrapper for type-safe JSON values:

```rust
use types::{Value, SchemaType};

// Construction
let v = Value::string("hello");
let v = Value::integer(42);
let v = Value::array(vec![Value::integer(1), Value::integer(2)]);
let v = Value::object(HashMap::from([("key".into(), Value::string("value"))]));
let v = Value::from(serde_json::json!({"name": "Alice"}));

// Validation
let schema = SchemaType::string();
assert!(v.validate(&schema).is_ok());

// Access inner value
let inner: &serde_json::Value = v.inner();
```

## HasSchema Trait

Types that can be validated and have their schema inferred:

```rust
pub trait HasSchema: Serialize + Deserialize {
    /// Validate this value against a schema
    fn validate(&self, schema: &SchemaType) -> Result<(), ValidationError>;
    
    /// Infer a schema from this value
    fn infer(&self) -> Result<SchemaType, InferenceError>;
}
```

Implemented by:
- `Value` - Infers schema from JSON structure
- `SchemaType` - Returns `meta_schema()` (schemas are self-describing)

```rust
use types::{Value, SchemaType, HasSchema};

let value = Value::object(HashMap::from([
    ("name".into(), Value::string("Alice")),
    ("age".into(), Value::integer(30)),
]));

let inferred = value.infer().unwrap();
// SchemaType::Object { properties: {name: String, age: Integer}, required: [] }
```

## States

Node types in a HADL graph:

```rust
pub enum State {
    User { prompt: String, schema: SchemaType },
    Tool { description: String, schema: SchemaType },
}
```

## Edges

Control flow between nodes:

```rust
pub enum Edge {
    Ok,   // Success path
    Err,  // Error/rejection path
}
```

## RuntimeEvent

Events emitted during runtime execution:

```rust
pub enum RuntimeEvent {
    Started,                        // Runtime started
    NodeEntered(NodeIndex),         // Moved to a new node
    UserPrompt(String),             // Waiting for user input
    UserInput(Value),               // User provided input
    ToolExecuting(String),          // Tool is being executed
    ToolComplete(Value),            // Tool completed
    ReasoningDelta(String),         // Streaming reasoning delta
    Reasoning(String),              // Complete reasoning block
    AssistantDelta(String),         // Streaming assistant message
    Completed(Value),               // Execution completed
    Error(String),                  // Error occurred
}
```

## Errors

| Type | Description |
|------|-------------|
| `ValidationError` | Schema validation failed (type mismatch, out of range, pattern, etc.) |
| `RuntimeError` | Runtime execution error (no start node, invalid node, SDK error, etc.) |
| `InferenceError` | Cannot infer schema (e.g., heterogeneous array) |

### ValidationError Variants

- `TypeMismatch { expected, found }`
- `OutOfRange { value, minimum, maximum }`
- `StringLength { length, min_length, max_length }`
- `ArrayLength { length, min_items, max_items }`
- `PatternMismatch { value, pattern }`
- `InvalidPattern { pattern, error }`
- `EnumMismatch { value, allowed }`
- `ArrayItem { index, error }`
- `ObjectProperty { property, error }`

### RuntimeError Variants

- `NoStartNode` - Graph has no entry point
- `InvalidNode` - Invalid node index
- `SchemaConversion(String)` - Schema conversion error
- `SchemaValidation(ValidationError)` - Validation failed
- `Input(String)` - Input error
- `CopilotSdk(String)` - Copilot SDK error
- `Json(serde_json::Error)` - JSON parsing error

## Testing

```bash
cargo test -p types
```
