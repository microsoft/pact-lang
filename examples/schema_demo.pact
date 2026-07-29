// Schema typing demo: gradual typing with runtime schema generation
//
// This example demonstrates how Pact's gradual type system works:
// 1. A gen generates a JSON Schema at runtime
// 2. The schema becomes a concrete type for subsequent bindings
// 3. Field access is validated against the generated schema
// 4. Schemas can be reassigned and the type context updates

@retries 3

workflow schema_demo() -> String {
    // Step 1: Generate a schema dynamically
    let user_schema: Schema = gen "Generate a JSON Schema for a user with fields: name (string), age (integer), active (boolean)"

    // Step 2: Use the schema as a type annotation
    let person: user_schema = gen "Generate a sample user named Alice who is 30 and active"

    // Step 3: Access fields — validated against the generated schema
    say "Got user: `person.name`, age `person.age`"

    // Step 4: Schema in a for loop — re-evaluated each iteration
    let table_names = js ["users", "products"]
    for table_name in table_names {
        let table_schema: Schema = gen "Generate a schema for a `table_name` table"
        let row: table_schema = gen "Generate a sample row for `table_name`"
        say "Sample `table_name` row: `row`"
    }

    "done"
}
