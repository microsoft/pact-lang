workflow schema_builder() -> Schema {
    var request = ask "What data schema are we building today?"
    var retry: Bool = true
    var schema: Schema = gen "Create a JSON schema for: `request`"
    while (retry) {
        request = say "Does this schema look ok? Provide feedback:\n`schema`"
        retry = gen "convert `request` to Bool"
        if (retry) {
            say "Apologies, retrying..."
            schema = gen "Create a JSON schema for: `request`"
        }
    }
    schema
}
