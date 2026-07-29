// Dynamic Roles — LLM-Invented Roles with Co-Generated Policies
//
// The LLM invents role names AND generates restrictions for them.
// Neither the roles nor the policies exist before runtime.
//
// Demonstrates:
//   - Dynamic `as role` syntax (variable principal, not string literal)
//   - Gradual policy with permit + forbid rules for invented roles
//   - enforce expression activating the generated policy
//   - Cedar semantics: forbid always wins over permit
//   - Scoped principal validation against dynamically generated roles
//
// Run:
//   pact examples/dynamic_roles.pact
//   pact examples/dynamic_roles.pact --copilot

@retries 3

workflow team_task() -> String {
    let task = ask "Describe the task for the team"

    // LLM picks role names — these don't exist until runtime
    let researcher: String = gen "Return a single-word role name for someone who researches information for: `task`"
    let writer: String = gen "Return a single-word role name for someone who writes the final output for: `task`"

    // LLM generates policy restricting each invented role
    let team_policy: Policy = gen "Generate a Cedar policy JSON with version 1.0, policies array, and enforcement object. Include: 1) permit-all-default (effect permit, principal/action/resource all type any), 2) a forbid rule for node_type `researcher` blocking execute_tool when file_matches 'write' or 'publish' or 'delete', 3) a forbid rule for node_type `writer` blocking execute_tool when file_matches 'database' or 'query' or 'search'. Use enforcement mode strict, fail_fast true, default_effect forbid."

    // Activate the policy — validates actions and checks that
    // researcher/writer roles used below are defined in the policy
    enforce team_policy

    // Researcher role: can research but not write/publish/delete
    let research: String = gen "Search the web for information about: `task`" as researcher
    say "`researcher` found: `research`"

    // Writer role: can write but not query databases
    let draft: String = gen "Write a summary based on: `research`" as writer
    say "`writer` wrote: `draft`"

    draft
}
