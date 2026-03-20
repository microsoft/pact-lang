# Policy — Runtime Authorization for HADL Workflows

Cedar-based runtime authorization for HADL agentic workflows.

## Overview

The policy crate enforces security constraints on HADL workflows at runtime. Every action an AI agent takes — reading files, writing files, executing tools, invoking agents — is checked against Cedar policies before execution. If a policy forbids the action, the workflow is terminated immediately (in Strict mode).

The system is built on two pillars:

1. **Authorization Triplets** — Every action is modeled as a `(Principal, Action, Resource)` tuple
2. **Cedar Policy Engine** — Amazon's Cedar language evaluates permit/forbid decisions

## Quick Start

### 1. Define a policy file

```json
{
  "version": "1.0",
  "policies": [
    {
      "id": "permit-all-default",
      "description": "Baseline permit (Cedar is default-deny)",
      "effect": "permit",
      "principal": { "type": "any" },
      "action": { "type": "any" },
      "resource": { "type": "any" }
    },
    {
      "id": "forbid-destructive-tools",
      "description": "Block destructive shell commands",
      "effect": "forbid",
      "principal": { "type": "node_type", "node_type": "tool" },
      "action": { "type": "execute_tool" },
      "resource": { "type": "any" },
      "conditions": [{
        "type": "file_matches",
        "pattern": "rm -rf"
      }]
    }
  ],
  "enforcement": {
    "mode": "strict",
    "fail_fast": true,
    "default_effect": "forbid"
  }
}
```

### 2. Run with policies

Policies are loaded globally via the `--policy` flag — they apply to every action in the program:

```bash
hadl program.hadl --policy policies.json
hadl program.hadl --tui --policy policies.json
```

## Policy File Format

### Structure

```json
{
  "version": "1.0",
  "policies": [ ... ],
  "enforcement": {
    "mode": "strict | audit | disabled",
    "fail_fast": true,
    "default_effect": "forbid"
  }
}
```

### Policy Rules

Each policy has:

| Field | Type | Description |
|-------|------|-------------|
| `id` | string | Unique identifier |
| `description` | string | Human-readable explanation |
| `effect` | `"permit"` or `"forbid"` | Whether this policy allows or blocks |
| `principal` | object | Who is performing the action |
| `action` | object | What operation is being performed |
| `resource` | object | What is being acted upon |
| `conditions` | array (optional) | Additional boolean conditions |

### Principal Patterns

| Type | Fields | Matches |
|------|--------|---------|
| `any` | — | Any call site |
| `node_type` | `node_type`: `"tool"`, `"user"`, `"agent"` | Call sites of a specific type |
| `node_id` | `node_id`: integer | A specific call site by ID |
| `any_of` | `patterns`: array | Matches if any sub-pattern matches |

### Action Patterns

| Type | Description |
|------|-------------|
| `any` | Any action |
| `action_type` | Custom action type matching (via `action` string field) |
| `read_file` | File read operations via Copilot SDK |
| `write_file` | File write operations via Copilot SDK |
| `invoke_agent` | Invoking an LLM agent |
| `execute_tool` | Executing an LLM tool call |
| `any_of` | Matches if any sub-pattern matches |

### Resource Patterns

Resources are always `Resource::NodeOutput { node_id }` — the output of a specific call site. Resource patterns match against these:

| Type | Fields | Description |
|------|--------|-------------|
| `any` | — | Any resource |
| `any_of` | `patterns`: array | Matches if any sub-pattern matches |

### Conditions

Conditions add boolean logic on top of the triplet matching. The `file_matches` condition checks whether the action's description or command text contains a given substring:

| Type | Fields | Description |
|------|--------|-------------|
| `file_matches` | `pattern`: string | Action description/command text contains the substring (e.g., `"rm -rf"`) |
| `or` | `conditions`: array | True if any sub-condition is true |
| `and` | `conditions`: array | True if all sub-conditions are true |
| `not` | `condition`: object | Negates a condition |

## Enforcement Modes

| Mode | Behavior |
|------|----------|
| `strict` | Violations terminate the workflow immediately (fail-fast) |
| `audit` | Violations are logged to stderr but execution continues |
| `disabled` | All policy checks are skipped |

In `strict` mode with `fail_fast: true`, the runtime returns a `PolicyViolation` error on the first denied action. The agent cannot retry or work around the denial.

## How It Works at Runtime

The interpreter calls `check_policy()` before every tool or agent execution. Each call:

1. Assigns a monotonic call-site ID to the action
2. Builds a `Principal` from the call-site ID and type (e.g., `"tool"` or `"agent"`)
3. Builds an `Action` — either `ExecuteTool`, `ReadFile`, `WriteFile`, or `InvokeAgent`
4. Constructs a `Resource::NodeOutput` from the call-site ID
5. Assembles the full `(Principal, Action, Resource)` authorization triplet
6. Evaluates the triplet against Cedar policies
7. Returns approved or denied — a denial produces a `PolicyViolation` error

For file operations (Read, Write) routed through the Copilot SDK, the permission handler maps the request kind (`read`, `write`) to an authorization triplet and evaluates it before the SDK executes the operation.

## Example Policies

### Block destructive tool commands

```json
{
  "id": "forbid-destructive-tools",
  "effect": "forbid",
  "principal": { "type": "node_type", "node_type": "tool" },
  "action": { "type": "execute_tool" },
  "resource": { "type": "any" },
  "conditions": [{
    "type": "or",
    "conditions": [
      { "type": "file_matches", "pattern": "rm -rf" },
      { "type": "file_matches", "pattern": "sudo" }
    ]
  }]
}
```

### Restrict agents to read-only operations

```json
{
  "id": "forbid-agent-writes",
  "effect": "forbid",
  "principal": { "type": "node_type", "node_type": "agent" },
  "action": { "type": "write_file" },
  "resource": { "type": "any" }
}
```

### Permit only specific call sites

```json
{
  "id": "permit-trusted-tool",
  "effect": "permit",
  "principal": { "type": "node_id", "node_id": 0 },
  "action": { "type": "any" },
  "resource": { "type": "any" }
}
```

## Debugging

Policy checks emit log lines to stderr:

```
[Policy DEBUG] Session created with request_permission: true
[Policy DEBUG] Permission handler invoked — kind='execute_tool', node_id=3
[Policy DENIED] forbid-destructive-tools - Cedar policy forbids this action
```

Use `audit` mode during development to see what would be denied without terminating:

```json
{ "enforcement": { "mode": "audit" } }
```

## Crate API

### Key Types

```rust
// Load policies from file
let spec = PolicySpec::from_file("policies.json")?;

// Create Cedar validator
let validator = CedarValidator::new(spec)?;

// Build an authorization triplet
let triplet = AuthTriplet::new(
    Principal::new(1, "tool"),
    Action::ExecuteTool { description: "rm -rf /tmp".to_string() },
    Resource::NodeOutput { node_id: 1 },
);

// Validate
match validator.validate_request(&triplet) {
    Ok(()) => println!("Allowed"),
    Err((policy_id, reason)) => println!("Denied by {}: {}", policy_id, reason),
}
```

### Attaching to Runtime

```rust
let ctx = InterpreterContext {
    input_provider: Arc::new(StdinInput),
    copilot_client: None,
    policy_validator: Some(Arc::new(validator)),
    event_tx: None,
};
let mut interp = Interpreter::new(ctx);
```
