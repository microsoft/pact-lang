// Hotel Booking System — Gradual Schema Typing + Self-Healing
//
// The gen generates a booking form schema based on the user's request.
// Pact re-typechecks with the concrete schema, so field access is validated.
// If the schema is wrong (e.g., missing fields), @retries triggers
// self-healing: the gen is re-invoked with the type error as feedback.
//
// Run: pact examples/booking.pact --copilot

@retries 3

workflow book_hotel() -> String {
    let request = ask "What kind of hotel are you looking for?"

    // Tool generates a JSON Schema — Pact resolves it to a concrete record type
    let form_schema: Schema = gen "Generate a JSON Schema for a hotel booking form based on: `request`. Include fields: name (string), check_in (string), check_out (string), room_type (string), guests (integer)"

    // This binding is type-checked against the generated schema
    let booking: form_schema = gen "Fill out the hotel booking form for: `request`"

    // Field access validated against the schema — if a field is missing,
    // the self-healing retry loop kicks in
    say "Your booking:\n  Name: `booking.name`\n  Check-in: `booking.check_in`\n  Check-out: `booking.check_out`\n  Room: `booking.room_type`\n  Guests: `booking.guests`"
}
