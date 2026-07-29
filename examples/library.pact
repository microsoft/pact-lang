// Library Catalog — Nested Schema + For Loop
//
// Generates a schema for books, then populates a catalog.
// Field access on schema-typed array elements is validated.
//
// Run: pact examples/library.pact --copilot

@retries 2

workflow catalog() -> String {
    let genre = ask "What genre should the catalog cover?"

    // Generate a schema for books
    let book_schema: Schema = gen "Generate a JSON Schema for a library book with fields: title (string), author (string), year (integer), genre (string)"

    // Generate an array of books conforming to the schema
    let books: Schema = gen "Generate 3 sample `genre` books"

    // Iterate and display — field access validated against generated schema
    for book in books {
        say "  `book.title` by `book.author` (`book.year`) — `book.genre`"
    }

    "Catalog complete"
}
