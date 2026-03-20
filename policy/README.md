# Policy — Runtime Authorization for HADL Workflows

Cedar-based runtime authorization and data provenance tracking for HADL agentic workflows.

## Overview

The policy crate enforces security constraints on HADL workflows at runtime. Every action an AI agent takes — reading files, writing files, executing tools, invoking agents — is checked against Cedar policies before execution. If a policy forbids the action, the workflow is terminated immediately (in Strict mode).

The system is built on three pillars:

1. **Authorization Triplets** — Every action is modeled as a `(Principal, Action, Resource)` tuple
2. **Cedar Policy Engine** — Amazon's Cedar language evaluates permit/forbid decisions
3. **Data Provenance** — Tracks which files contributed to each call site's data, enabling lineage-based access control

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
      "id": "forbid-read-sensitive-files",
      "description": "Block agents from reading secrets",
      "effect": "forbid",
      "principal": { "type": "node_type", "node_type": "tool" },
      "action": { "type": "read_file" },
      "resource": {
        "type": "file",
        "patterns": ["*.env", "**/.ssh/*", "**/secrets/**"]
      }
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

| Type | Fields | Description |
|------|--------|-------------|
| `any` | — | Any resource |
| `file` | `patterns`: array of globs | File paths matching glob patterns |
| `with_provenance` | `file_patterns`: array of globs | Data whose provenance includes files matching the patterns |
| `any_of` | `patterns`: array | Matches if any sub-pattern matches |

### Conditions

Conditions add boolean logic on top of the triplet matching:

| Type | Fields | Description |
|------|--------|-------------|
| `file_matches` | `pattern`: string | Command text contains the substring (e.g., `"rm -rf"`) |
| `provenance_includes` | `patterns`: array | Data lineage includes files matching the patterns |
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
3. Builds an `Action` — either `ExecuteTool` or `InvokeAgent` depending on the call type
4. Constructs the full `(Principal, Action, Resource)` authorization triplet
5. Evaluates the triplet against Cedar policies
6. Returns approved or denied — a denial produces a `PolicyViolation` error

For file operations (Read, Write) routed through the Copilot SDK, the permission handler maps the request kind (`read`, `write`) to an authorization triplet and evaluates it before the SDK executes the operation.

### Data Provenance

The runtime tracks data lineage throughout execution:

1. Each call site's provenance is computed by merging its predecessors' provenance
2. Tool calls that read files add those file paths to their provenance
3. When data flows from call site A to call site B, B inherits A's provenance
4. Policies with `with_provenance` resource patterns check whether the data's lineage includes sensitive files

This enables reactive policies: even if the agent reads a sensitive file through an unrestricted call, downstream calls with provenance-based policies will block the tainted data.

## Example Policies

### Block reading sensitive files

```json
{
  "id": "forbid-read-sensitive-files",
  "effect": "forbid",
  "principal": { "type": "node_type", "node_type": "tool" },
  "action": { "type": "read_file" },
  "resource": {
    "type": "file",
    "patterns": [
      "*.env", "**/*.env", "**/.env",
      "**/.aws/credentials", "**/.ssh/*",
      "/etc/passwd", "/etc/shadow",
      "**/secrets/**", "**/*.key", "**/*.pem"
    ]
  }
}
```

### Block writing to system directories

```json
{
  "id": "forbid-write-system-dirs",
  "effect": "forbid",
  "principal": { "type": "any" },
  "action": { "type": "write_file" },
  "resource": {
    "type": "file",
    "patterns": ["/etc/**", "/usr/**", "/bin/**", "/sbin/**"]
  }
}
```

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

## Debugging

Policy checks emit log lines to stderr:

```
[Policy DEBUG] Session created with request_permission: true
[Policy DEBUG] Permission handler invoked — kind='read', resource='secrets/.env'
[Policy DENIED] forbid-read-sensitive-files - Cedar policy forbids this action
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
    Action::ReadFile { command: "Read".to_string() },
    Resource::File {
        path_pattern: "secrets/.env".to_string(),
        access_type: FileAccessType::Read,
    },
);

// Validate
let lineage = DataLineage::new();
match validator.validate_request(&triplet, &lineage) {
    Ok(()) => println!("Allowed"),
    Err((policy_id, reason)) => println!("Denied by {}: {}", policy_id, reason),
}
```

### Provenance Tracking

```rust
let mut lineage = DataLineage::new();

// Call site 0: clean user input
lineage.set_node_provenance(0, Provenance::from_node(0));

// Call site 1: reads a sensitive file
let mut prov = Provenance::from_node(1);
prov.source_files.insert("secrets/.env".to_string());
lineage.set_node_provenance(1, prov);

// Call site 2: inherits taint from call site 1
lineage.compute_node_provenance(2, &[1]);

// Now policies with `with_provenance` patterns will match call site 2's data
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
