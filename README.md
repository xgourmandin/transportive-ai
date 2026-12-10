# Transportive AI

[![CI](https://github.com/xgourmandin/transportive-ai/actions/workflows/ci.yml/badge.svg)](https://github.com/xgourmandin/transportive-ai/actions/workflows/ci.yml)

Tooling for agentic development where business rules are explicit, checked
before any code is written, and carried unchanged to the coding agent.

The idea: AI coding goes wrong less because of weak prompts than because
business rules stay implicit. Here they live in a semiformal YAML spec. A
deterministic engine, `tai`, rejects missing or conflicting rules, and it
hands the agent a context pack: the exact rules for each context of a feature.

Status: **phase 2**: spec format and engine (phase 1), plus a Claude Code
plugin whose hooks make the process binding. Gherkin test generation and
traceability come next.

The process the plugin enforces:

- The AI never decides what "correct" means. Humans approve rules.
- Code is written only for a feature whose `tai check --feature` is green,
  from that feature's context pack.
- Hooks enforce this mechanically; skills explain it to the agent.

## Install

The CLI (needed by the plugin's hooks):

```sh
cargo install --git https://github.com/xgourmandin/transportive-ai tai
# or, from a clone:
cargo install --path tai
```

The Claude Code plugin, from inside Claude Code:

```
/plugin marketplace add xgourmandin/transportive-ai
/plugin install tai@transportive-ai
```

(On Claude Code 2.1.275 or later, in one step:
`/plugin install tai --marketplace xgourmandin/transportive-ai`.)

Then add [`plugin/templates/CLAUDE.md`](plugin/templates/CLAUDE.md) to your
repository's `CLAUDE.md`, and add `.tai/` to `.gitignore` (tai also writes a
`.tai/.gitignore` itself).

## Spec layout

```
spec/
  tai.yaml              # approvers and guarded paths (optional)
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

### Guarded paths

The hooks guard two kinds of directories, relative to the directory that
contains `spec/`. Defaults shown:

```yaml
paths:
  source: [src]           # business code: edits need an active, green feature
  generated: [tests/spec] # generated from the spec: never edited by hand or agent
```

## Commands

| Command | Does |
| --- | --- |
| `tai check` | Checks the whole spec: schema, ids, references, cycles, examples, approvals, conflicts, invariant overrides, transitions |
| `tai check --feature F-007` | Gates one feature before coding. Also checks gaps, unapproved or uncited rules and open questions, and prints the coverage matrix |
| `tai resolve F-007` | Writes the context pack (Markdown or `--format json`). Refuses if the feature check fails |
| `tai start F-007` | Gates the feature; if green, writes the context pack to `.tai/context/F-007.md` and makes F-007 the active feature (`.tai/active.json`: feature, spec hash, start time) |
| `tai stop` | Clears the active feature |
| `tai status` | Shows the active feature, whether its check is still green and whether the spec changed since start |
| `tai approve R-X --by NAME` | Approves a rule: sets `status: approved` and adds `NAME` to `approved_by`. Checks `NAME` against the domain's approvers. For humans |
| `tai hook pre-tool-use` / `tai hook stop` | Claude Code hook handlers: read the hook event JSON on stdin, print the decision JSON |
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

`tai approve` edits the rule's block in place (its `status` line and its
`approved_by` list), so comments and the rest of the file are preserved; a
comment on the old `status` line is dropped. It re-parses the result and
writes nothing if anything else would change, or if the rule uses a layout it
does not handle (such as a one-line flow mapping): then approve by hand.

## Claude Code plugin

The plugin lives in [`plugin/`](plugin). Skills, run in this order:

| Skill | Does |
| --- | --- |
| `/tai:extract` | Mines rules from code, docs, tickets or interviews into `draft` rules with `source`, examples and open questions |
| `/tai:feature` | Turns a request into `spec/features/F-xxx.yaml`, runs the feature gate and lists the gaps as questions |
| `/tai:review-spec` | Walks the human through conflicts, gaps, open questions and drafts, one decision at a time; records approvals with `tai approve` |
| `/tai:implement F-xxx` | `tai start`, then codes from `.tai/context/F-xxx.md` only, tagging code with `@rule R-...` |
| `/tai:verify F-xxx` | Feature check, project tests, then the read-only `tai-verifier` subagent: per-rule verdicts with file:line evidence |

### Hooks

`PreToolUse` (Edit, Write, MultiEdit, NotebookEdit, Bash, PowerShell) runs
`tai hook pre-tool-use`; `Stop` runs `tai hook stop`. In a repository without
a `spec/` directory (or `$TAI_SPEC`) they allow everything. If `tai` is not
installed in a repository that has one, they fail closed and say how to
install it.

| Tool call | Decision |
| --- | --- |
| Edit/Write under `.tai/` | deny: only tai writes it |
| Edit/Write under a `generated` dir | deny |
| Edit/Write under a `source` dir | deny unless a feature is active (`tai start`), its feature check is green now, and the spec is unchanged since start (else: rerun `tai start`) |
| Edit/Write of `spec/rules/*.yaml` | the file is compared before and after the edit. deny if an `approved` rule changes or disappears, or if a rule becomes `approved` or gains `approved_by`. Drafts are free. An edit that leaves the file unparseable is allowed with a note (`tai check` reports it) |
| Edit/Write of `spec/tai.yaml` | ask: the approval policy is the human's |
| Bash running `tai approve` | ask: the human confirms the approval in the permission prompt |
| Bash writing into `.tai/`, a `generated` dir or `spec/rules/` (redirection, `sed -i`, `perl -i`, `tee`, `cp`, `mv`, `rm`, ...) | deny (best effort) |
| Anything else | no decision: the normal permission flow applies |

| Stop | Decision |
| --- | --- |
| Active feature, check fails or spec changed since start | block once with the diagnostics, so the agent fixes them or reports what needs a human |
| No active feature, `tai check` has errors | block once |
| Already continuing because of this hook (`stop_hook_active`) | allow, to avoid loops on issues only a human can fix |

### Limits

- The Bash screen is best effort: a shell command can always write a file in
  a way the hook does not recognise. The hooks keep an honest agent on the
  path; they are not a sandbox.
- Hooks only see Claude's tool calls. Humans edit files directly.
- The backstop is CI: run `tai check` (and `tai check --feature` for the
  features a change implements) on every pull request, and protect
  `spec/` with code owners so approvals are reviewed.

```yaml
# .github/workflows/tai.yml
name: tai
on: [pull_request]
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - run: cargo install --git https://github.com/xgourmandin/transportive-ai tai
      - run: tai check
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
