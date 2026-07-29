// Gradual Policy — Dynamic Runtime Authorization
//
// The LLM generates a Cedar policy JSON at runtime.
// The `enforce` expression activates the policy after user approval.
// All subsequent gen calls are checked against the active policy.
//
// Demonstrates:
//   - Policy type annotation on gen output (schema injected via SDK)
//   - Policy generated before principal is known
//   - enforce expression activating the policy
//   - Dynamic principal via `as role` variable
//   - Admin can access both usage.txt and salaries.txt
//   - Analyst/auditor can only access usage.txt
//
// Run: pact examples/gradual_policy.pact --copilot

@retries 3

workflow secure_data_query() -> String {
    // Step 1: Generate the policy — defines what each role can do.
    //         The SDK injects the PolicySpec JSON schema automatically
    //         because of the `: Policy` type annotation.
    let restrictions: Policy = gen "Generate an access-control policy for a data query system. Admins have full access to all data and files. Analysts and auditors are restricted from accessing any salaries files. Deny access by default for unknown roles."

    // Step 2: Activate the policy — all subsequent gen calls are checked.
    enforce restrictions

    // Step 3: Now ask the user for their role (principal)
    let role = ask "What is your role? (analyst / auditor / admin)"

    // Step 4: Access files — checked against the active policy
    let usage: String = gen "Read the contents of usage.txt" as role
    say "Usage data: `usage`"

    let salaries: String = gen "Read the contents of salaries.txt" as role
    say "Salary data: `salaries`"

    "done"
}
