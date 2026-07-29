// Vacation Planner — JS Interop + Budget Tracking
//
// Uses JavaScript expressions for arithmetic (budget calculations)
// and backtick interpolation for inline computation.
//
// Run: pact examples/vacation.pact --copilot

workflow plan_vacation() -> String {
    let budget_str = ask "What is your total vacation budget (in dollars)?"
    var remaining: Number = js parseInt(budget_str)

    let destination: String = gen "Suggest a vacation destination for a budget of $`budget_str`"

    let flight_cost: Number = gen "Estimate round-trip flight cost to `destination` as a number"
    remaining = js remaining - flight_cost

    let hotel_cost: Number = gen "Estimate 7-night hotel cost in `destination` as a number"
    remaining = js remaining - hotel_cost

    let activities_cost: Number = gen "Estimate cost of 3 activities in `destination` as a number"
    remaining = js remaining - activities_cost

    say "Trip to `destination`:\n  Flight: $`flight_cost`\n  Hotel (7 nights): $`hotel_cost`\n  Activities: $`activities_cost`\n  Remaining budget: $`remaining`"
}
