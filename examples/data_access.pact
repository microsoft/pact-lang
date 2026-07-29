// Sensitive Data Access Control — Policy + Agent Principals
//
// Two agents with different access levels:
//   - "analyst" can query public data
//   - "auditor" can query financial records
//   - "analyst" is blocked from salary/financial queries by Cedar policy
//
// Run without policy (all succeed):
//   pact examples/data_access.pact
//
// Run with policy (analyst blocked from salary):
//   pact examples/data_access.pact --policy examples/data_access_policy.json

@policy "data_access_policy.json"

workflow data_report() -> String {
    // Analyst queries public data — permitted
    let public_stats: String = gen "Query public website usage statistics" as "analyst"
    say "Public stats: `public_stats`"

    // Auditor queries financials — permitted (auditor has access)
    let financials: String = gen "Query quarterly revenue and financial summary" as "auditor"
    say "Financial summary: `financials`"

    // Analyst tries to access salary data — BLOCKED by policy
    let salaries: String = gen "Query employee salary database" as "analyst"
    say "Salaries: `salaries`"

    "Report complete"
}
