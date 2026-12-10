# Transportive AI

Tooling for agentic development where business rules are explicit, checked
before any code is written, and carried unchanged to the coding agent.

The idea: AI coding goes wrong less because of weak prompts than because
business rules stay implicit. Here they live in a semiformal YAML spec. A
deterministic engine, `tai`, rejects missing or conflicting rules, and it
hands the agent a context pack: the exact rules for each context of a feature.

Status: **phase 1** (spec format and engine). The Claude Code plugin,
Gherkin test generation and traceability come next.

## Install

```sh
cargo install --path tai
```

## Spec layout

```
spec/
  tai.yaml              # approvers (optional)
  contexts/*.yaml       # situations that change behaviour
  rules/*.yaml          # one business rule each: invariant or contextual
  transitions/*.yaml    # moving between contexts
  features/*.yaml       # units of work for the agents
```

See [`examples/refunds/spec`](examples/refunds/spec) for a complete example.
JSON Schemas for editor autocomplete are in [`schema/`](schema) and are
regenerated with `tai schema`.

### Resolution

For a decision point in a context:

1. An invariant always wins. A contextual rule that contradicts one is an error.
2. Otherwise the contextual rule with the highest `precedence` wins (default 0).
3. On a tie, the rule naming the most specific context wins. A rule on
   `contract.prorated` beats one on its parent `contract`.
4. Rules still tied that disagree are a conflict.

### Approvals

Only `approved` rules can drive code. `approved_by` must list at least the
required number of approvers, set in `spec/tai.yaml`, globally or per domain:

```yaml
approvers:
  default: { required: 1, people: [xavier] }
  domains:
    refunds: { required: 2, people: [xavier, finance-lead] }
```

## Commands

| Command | Does |
| --- | --- |
| `tai check` | Checks the whole spec: schema, ids, references, cycles, examples, approvals, conflicts, invariant overrides, transitions |
| `tai check --feature F-007` | Gates one feature before coding. Also checks gaps, unapproved or uncited rules and open questions, and prints the coverage matrix |
| `tai resolve F-007` | Writes the context pack (Markdown or `--format json`). Refuses if the feature check fails |
| `tai schema` | Writes the JSON Schemas |

All commands take `--spec <dir>` (default `spec`). Exit codes: 0 = no errors,
1 = spec errors, 2 = usage or I/O error. `check --format json` emits
machine-readable diagnostics with stable codes (`E-GAP`, `E-CONFLICT`, ...).

```
$ tai --spec examples/refunds/spec check --feature F-007
Coverage for F-007:

context           | refund_amount           | duplicate_execution
contract.standard | full (R-REFUND-002)     | forbidden (R-REFUND-001)
contract.prorated | prorated (R-REFUND-003) | forbidden (R-REFUND-001)

feature F-007: OK (0 warning(s))
```

## Diagnostic codes

| Code | Meaning |
| --- | --- |
| `E-SCHEMA` | File unreadable or not matching the schema |
| `E-DUP-ID` | Id defined twice |
| `E-DANGLING` | Reference to an unknown context, rule or feature |
| `E-CYCLE` | Context extends itself |
| `E-NO-EXAMPLE` | Rule without examples |
| `E-CONFLICT` | Rules of equal rank disagree on a decision point |
| `E-INVARIANT-OVERRIDE` | Contextual rule contradicts an invariant |
| `E-GAP` | No rule decides a feature's decision point in one of its contexts |
| `E-TRANSITION` | Transition leaves a decision point unspecified, carries a value that differs, or changes an invariant |
| `E-UNAPPROVED` | Feature relies on a rule that is not approved |
| `E-UNCITED` | Governing rule missing from the feature's `rules` |
| `E-OPEN-QUESTION` | Feature still has open questions |
| `E-APPROVAL` | Approved rule lacks the required approvers |
| `W-REDUNDANT`, `W-UNUSED` | Warnings |
