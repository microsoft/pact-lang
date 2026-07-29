// Car Recommendation — Workflow Generation + Eval
//
// The gen generates a scoring workflow as a first-class value,
// then eval runs it on each car to produce scores.
//
// Run: pact examples/car_advisor.pact --copilot

workflow pick_car() -> String {
    let prefs = ask "What matters most in a car? (e.g., fuel economy, safety, price)"

    // Tool generates a workflow (JSON-serialized AST) that scores cars
    let scorer: (String -> Number) = gen "Create a Pact workflow that takes a car description (String) and returns a score from 1-10 (Number) based on these preferences: `prefs`"

    let cars: Schema = gen "List 3 popular cars as short one-line descriptions"

    // Eval calls the generated workflow for each car
    for car in cars {
        let score: Number = eval scorer(car)
        say "  `car` — Score: `score`/10"
    }

    gen "Based on the scores, recommend the best car and explain why"
}
