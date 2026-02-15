# Policy - Runtime Authorization for HADL Workflows

Cedar-based runtime authorization and data provenance tracking for HADL agentic workflows.

## Overview

The policy crate enforces security constraints on HADL workflows at runtime. Every action an AI agent takes — reading files, executing shell commands, receiving data bindings — is checked against Cedar policies before execution. If a policy forbids the action, the workflow is terminated immediately (in Strict mode).

The system is built on three pillars:

1. **Authorization Triplets** — Every action is modeled as a `(Principal, Action, Resource)` tuple
2. **Cedar Policy Engine** — Amazon's Cedar language evaluates permit/forbid decisions
3. **Data Provenance** — Tracks which files contributed to each node's data, enabling lineage-based access control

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

### 2. Assign policies to workflow nodes

Every Tool node must have a `policies` array:

```json
{
  "id": 1,
  "type": "tool",
  "policies": ["forbid-read-sensitive-files"],
  "description": "Analyze a file",
  "inputs": [{ "name": "file_path", "schema": { "type": "string" } }],
  "output": { "type": "string" }
}
```

The `policies` array controls which policies are enforced for that node:

| Value | Meaning |
|-------|---------|
| `[]` | No policies enforced — the agent runs unrestricted |
| `["*"]` | All policies from the policy file are enforced |
| `["id1", "id2"]` | Only the specified policy IDs are enforced |

When specific IDs are listed, all `permit` policies (baseline) are always included alongside the requested `forbid` policies.

### 3. Run with policies

```bash
cargo run -- run workflow.json --policy policies.json
cargo run -- tui workflow.json --policy policies.json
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
| `id` | string | Unique identifier (referenced in node `policies` arrays) |
| `description` | string | Human-readable explanation |
| `effect` | `"permit"` or `"forbid"` | Whether this policy allows or blocks |
| `principal` | object | Who is performing the action |
| `action` | object | What operation is being performed |
| `resource` | object | What is being acted upon |
| `conditions` | array (optional) | Additional boolean conditions |

### Principal Patterns

| Type | Fields | Matches |
|------|--------|---------|
| `any` | — | Any node |
| `node_type` | `node_type`: `"tool"`, `"user"`, `"plugin"` | Nodes of a specific type |
| `plugin_type` | `plugin_type`: `"bash"`, `"javascript"` | Plugin nodes of a specific type |
| `node_id` | `node_id`: integer | A specific node by ID |
| `any_of` | `patterns`: array | Matches if any sub-pattern matches |

### Action Patterns

| Type | Description |
|------|-------------|
| `any` | Any action |
| `read_file` | File read operations (Read, Glob, Grep, cat, head, etc.) |
| `write_file` | File write operations (Write, Edit) |
| `receive_binding` | Receiving a data binding from another node |
| `execute_plugin` | Executing a plugin (optionally filtered by `plugin_type`) |
| `invoke_agent` | Invoking an AI agent |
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
| `binding_name_matches` | `pattern`: string | Binding name equals the pattern (e.g., `"password"`) |
| `file_matches` | `pattern`: string | Command text contains the substring (e.g., `"rm -rf"`) |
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

The policy system enforces authorization at two layers during Tool node execution:

### Layer 1: Permission Handler (built-in tools)

When the AI agent calls built-in CLI tools (Read, Write, Bash), the Copilot SDK sends a permission request before execution. The runtime:

1. Maps the request kind (`read`, `write`, `shell`) to an authorization triplet
2. Evaluates the triplet against Cedar policies
3. Returns approved or denied

For shell commands, an additional check extracts file paths from commands like `cat .env` and validates them against file-read policies.

### Layer 2: Tool Handler (custom tool output)

When the AI agent calls the `hadl_tool` custom tool, the runtime:

1. Recursively walks the full JSON argument tree
2. Checks every field name at any nesting depth against `binding_name_matches` conditions
3. Catches sensitive fields like `password`, `api_key`, `token` regardless of where they appear in the structure

### Data Provenance

The runtime tracks data lineage throughout execution:

1. Each node's provenance is computed by merging its predecessors' provenance
2. Plugin nodes that read files add those file paths to their provenance
3. When data flows from node A to node B, B inherits A's provenance
4. Policies with `with_provenance` resource patterns check whether the data's lineage includes sensitive files

This enables reactive policies: even if the agent reads a sensitive file through an unrestricted node, downstream nodes with provenance-based policies will block the tainted data.

## Example Policies

### Block sensitive field names in tool output

```json
{
  "id": "forbid-sensitive-fields",
  "effect": "forbid",
  "principal": { "type": "node_type", "node_type": "tool" },
  "action": { "type": "receive_binding" },
  "resource": { "type": "any" },
  "conditions": [{
    "type": "or",
    "conditions": [
      { "type": "binding_name_matches", "pattern": "password" },
      { "type": "binding_name_matches", "pattern": "secret" },
      { "type": "binding_name_matches", "pattern": "api_key" },
      { "type": "binding_name_matches", "pattern": "token" }
    ]
  }]
}
```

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

### Block tainted data from reaching agents

```json
{
  "id": "forbid-tainted-data",
  "effect": "forbid",
  "principal": { "type": "node_type", "node_type": "tool" },
  "action": { "type": "receive_binding" },
  "resource": {
    "type": "with_provenance",
    "file_patterns": ["*.env", "**/.aws/credentials", "**/secrets/**"]
  }
}
```

### Block destructive bash commands

```json
{
  "id": "forbid-destructive-bash",
  "effect": "forbid",
  "principal": { "type": "plugin_type", "plugin_type": "bash" },
  "action": { "type": "execute_plugin", "plugin_type": "bash" },
  "resource": { "type": "any" },
  "conditions": [{
    "type": "or",
    "conditions": [
      { "type": "file_matches", "pattern": "rm -rf" },
      { "type": "file_matches", "pattern": "sudo" },
      { "type": "file_matches", "pattern": "mkfs" }
    ]
  }]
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

## Debugging

Policy checks emit log lines to stderr:

```
[Policy DEBUG] Session created with request_permission: true
[Policy DEBUG] Node scoped to policies: ["forbid-read-sensitive-files"]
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

// Create a filtered validator for specific policy IDs
let scoped = validator.filtered(&["forbid-read-sensitive-files".to_string()])?;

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

// Node 0: clean user input
lineage.set_node_provenance(0, Provenance::from_node(0));

// Node 1: reads a sensitive file
let mut prov = Provenance::from_node(1);
prov.source_files.insert("secrets/.env".to_string());
lineage.set_node_provenance(1, prov);

// Node 2: inherits taint from Node 1
lineage.compute_node_provenance(2, &[1]);

// Now policies with `with_provenance` patterns will match Node 2's data
```

### Attaching to Runtime

```rust
let validator = CedarValidator::new(spec)?;
let lineage = DataLineage::new();

let runtime = HadlRuntime::new(graph)
    .with_plugins(plugin_manager)
    .with_policy(validator, lineage, EnforcementMode::Strict);
```
