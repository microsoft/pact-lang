# HADL Examples

Example workflows demonstrating HADL's embedded DSL.

## Running Examples

```bash
# Build all examples
cargo build --examples -p runtime

# Run a specific example (note: codegen not yet implemented, these parse-only for now)
cargo run --example schema -p runtime
```

## Examples

| File | Description |
|------|-------------|
| `hello.rs` | Greeting agent — simplest possible workflow |
| `schema.rs` | Interactive JSON schema builder with `var`/`while` feedback loop |
| `architect.rs` | Meta-workflow that generates and iterates on HADL workflows |
| `parallel.rs` | Async/await parallel computation |
| `plugin_demo.rs` | Text transformation with mutable loop control |
| `policy_demo.rs` | File analysis with type definitions |
| `antiquote.rs` | Rust antiquotation (`#expr`) in prompts |
| `code_review.rs` | Code review agent — reviews diff file-by-file with `for`/records |
| `research.rs` | Research agent — parallel search + iterative synthesis |
| `planner.rs` | Task planner — subtask breakdown with approval and record updates |
| `ralph.rs` | Agentic coding loop — plan requirements then pop/implement/push |

## DSL Syntax

Programs are written using the `hadl!` macro with `workflow` declarations:

```rust
use parser::hadl;

fn main() {
    hadl! {
        workflow hello() -> String {
            let name = user "What is your name?"
            tool "Generate a greeting for {name}"
        }
    }
}
```

See the main README for the full language reference.
