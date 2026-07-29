// Gradual Policy — Multi-Stage Enforcement
//
// Demonstrates multiple enforce points in a single workflow.
// Each enforce activates a new policy that adds restrictions.
// Principal validation is scoped between consecutive enforce statements.
//
// Stage 1: Basic role restrictions (analyst/auditor cannot access salaries)
// Stage 2: Tighter restrictions (analyst also blocked from HR data)
//
// Demonstrates:
//   - Multiple enforce expressions in one workflow
//   - Append-only policy merging (forbid rules accumulate)
//   - Scoped principal validation between enforce points
//   - Self-healing on invalid policy JSON via @retries
//   - SDK-injected PolicySpec schema (no schema in prompt)
//
// Run: pact examples/gradual_policy_updated.pact --copilot

@retries 3

workflow staged_enforcement() -> String {
    // Stage 1: Generate and enforce basic restrictions.
    // Policy is created before the user declares their role.
    let basic_rules: Policy = gen "Generate an access-control policy for a data query system. Admins have full access to all data and files. Analysts and auditors are restricted from accessing any salary-related files. Deny access by default for unknown roles."

    enforce basic_rules

    // Now ask the user for their role
    let role = ask "What is your role? (analyst / auditor / admin)"

    // These calls are checked against basic_rules:
    let usage_data: String = gen "Read the contents of usage.txt" as role
    say "Usage data: `usage_data`"

    // Stage 2: Generate additional restrictions (appended to existing)
    let hr_rules: Policy = gen "Generate additional access restrictions. Analysts and auditors must also be blocked from accessing HR records. Deny access by default."

    enforce hr_rules

    // After second enforce, both basic_rules AND hr_rules are active.
    // Analyst is now blocked from both salaries AND HR data.
    let hr_data: String = gen "Read the contents of hr_records.txt" as role
    say "HR data: `hr_data`"

    "done"
}
