# types

Core types for the HADL workspace.

## Modules

| Module | Description |
|--------|-------------|
| `schema` | JSON Schema ADT (`SchemaType`) and validation |
| `value` | Type-safe JSON value wrapper (`Value`) |
| `states` | State types (`User`, `Tool`) |
| `edges` | Edge type (`Ok`, `Err`) |
| `errors` | Error types (validation, schema, stateful) |
| `events` | Runtime events for UI updates |
| `has_schema` | `HasSchema` trait for validation and inference |
| `diagnostics` | Error diagnostic formatting |

## SchemaType

A strongly-typed ADT representing a subset of JSON Schema draft 2020-12:

```rust
pub enum SchemaType {
    Null,
    Boolean,
    Integer { minimum: Option<i64>, maximum: Option<i64> },
    Number { minimum: Option<f64>, maximum: Option<f64> },
    String { min_length: Option<usize>, max_length: Option<usize>, pattern: Option<String> },
    Array { items: Option<Box<SchemaType>>, min_items: Option<usize>, max_items: Option<usize> },
    Object { properties: HashMap<String, SchemaType> },
    Ref,
    Enum(Vec<String>),
}
```

### JSON Round-Trip

Converts to/from standard JSON Schema:

```rust
use types::SchemaType;
use serde_json::json;

// Parse from JSON
let schema: SchemaType = json!({
    "type": "object",
    "properties": {
        "name": { "type": "string" },
        "age": { "type": "integer", "minimum": 0 }
    }
}).try_into().unwrap();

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
let v = Value::object(vec![("key".into(), Value::string("value"))]);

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

let value = Value::object(vec![
    ("name".into(), Value::string("Alice")),
    ("age".into(), Value::integer(30)),
]);

let inferred = value.infer().unwrap();
// SchemaType::Object { properties: {name: String, age: Integer} }
```

## States

Node types in a HADL graph:

```rust
pub enum State {
    User { prompt: String, output_schema: SchemaType },
    Tool { description: String, output_schema: SchemaType },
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

## Events

Runtime events for UI updates:

```rust
pub enum RuntimeEvent {
    StateEntered { index: usize, state: State },
    Reasoning { text: String },
    StateCompleted { result: Value },
    StateError { error: String },
    WaitingForInput,
    InputReceived { value: Value },
}
```

## Errors

| Type | Description |
|------|-------------|
| `ValidationError` | Schema validation failed |
| `SchemaError` | Invalid schema structure |
| `InferenceError` | Cannot infer schema (e.g., heterogeneous array) |
| `StatefulError` | Runtime state machine error |

## Testing

```bash
cargo test -p types
```

Coverage: ~93% for schema module
