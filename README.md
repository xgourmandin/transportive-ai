# Transportive AI

[![CI](https://github.com/xgourmandin/transportive-ai/actions/workflows/ci.yml/badge.svg)](https://github.com/xgourmandin/transportive-ai/actions/workflows/ci.yml)

Tooling for agentic development where business rules are explicit, checked
before any code is written, and carried unchanged to the coding agent.

The idea: AI coding goes wrong less because of weak prompts than because
business rules stay implicit. Here they live in a semiformal YAML spec. A
deterministic engine, `tai`, rejects missing or conflicting rules, and it
hands the agent a context pack: the exact rules for each context of a feature.

Status: **phase 3**: spec format and engine (phase 1), a Claude Code plugin
whose hooks make the process binding (phase 2), and tests generated from the
spec (phase 3): Gherkin scenarios from the rules' examples and property tests
for invariants, with a TypeScript reference implementation. Traceability
comes next.

The process the plugin enforces:

- The AI never decides what "correct" means. Humans approve rules.
- Code is written only for a feature whose `tai check --feature` is green,
  from that feature's context pack.
- The implementing agent never writes the tests that judge it: they are
  generated from the spec. Its only test code is a small adapter that the
  verifier reviews.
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
  tai.yaml              # approvers, guarded paths, test commands (optional)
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
| `tai start F-007` | Gates the feature; if green, writes the context pack to `.tai/context/F-007.md`, regenerates F-007's tests if `tests:` is configured, and makes F-007 the active feature (`.tai/active.json`: feature, spec hash, start time) |
| `tai gen-tests F-007` | Writes F-007's tests into the first `generated` dir: `F-007.feature`, plus the runner files (see [Generated tests](#generated-tests)). `--check` writes nothing and exits 1 if the files on disk differ (CI drift check). `--runner cucumber-js\|none` overrides `tests.runner`. `--init-adapter` writes a `tests/tai-adapter.ts` template if there is none. Refuses if the feature check fails |
| `tai test [F-007]` | Runs `gen-tests --check`, then each `tests.commands` entry from the project dir, streaming output; exit 1 on any failure. Defaults to the active feature |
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

context                   | refund_amount           | duplicate_execution      | refund_bounds
contract.standard         | full (R-REFUND-002)     | forbidden (R-REFUND-001) | between_zero_and_paid (R-REFUND-005)
contract.prorated         | prorated (R-REFUND-003) | forbidden (R-REFUND-001) | between_zero_and_paid (R-REFUND-005)
contract.prorated.used_up | zero (R-REFUND-004)     | forbidden (R-REFUND-001) | between_zero_and_paid (R-REFUND-005)

feature F-007: OK (0 warning(s))
```

`tai approve` edits the rule's block in place (its `status` line and its
`approved_by` list), so comments and the rest of the file are preserved; a
comment on the old `status` line is dropped. It re-parses the result and
writes nothing if anything else would change, or if the rule uses a layout it
does not handle (such as a one-line flow mapping): then approve by hand.

## Generated tests

The implementing agent must never write the tests that judge it, so tai
generates them from the spec, deterministically:

- **Examples become Gherkin.** `tests/spec/F-007.feature` has one `Rule:`
  per rule governing the feature (as `tai resolve` computes it) and one
  scenario outline per rule, context and example shape, tagged
  `@<RULE-ID> @<context>`. Contextual rules appear in the contexts where
  they govern; invariants in every context of the feature. The `.feature`
  files are plain Gherkin in a small fixed vocabulary, so any Cucumber
  implementation can run them. tai validates each one with the
  [`gherkin`](https://github.com/cucumber-rs/gherkin) parser before writing.
- **Invariants become properties.** "For all inputs" cannot be checked by
  examples alone, so each invariant also gets a fast-check property test,
  run in every context and seeded with the rule's examples.

```gherkin
# GENERATED by tai from spec hash <sha256> — do not edit.
@F-007
Feature: F-007 Expose POST /orders/{id}/refund

  Rule: R-REFUND-003 Prorated contracts refund the unused share of the period.

    @R-REFUND-003 @contract.prorated
    Scenario Outline: R-REFUND-003 example 1 in contract.prorated
      Given the context "contract.prorated"
      And "contract.type" is "prorated"
      And "days_used" is <days_used>
      And "paid" is <paid>
      And "period_days" is <period_days>
      When the action "request_refund" is performed
      Then "refund" should be <refund>

      Examples:
        | days_used | paid  | period_days | refund |
        | 10        | 120.0 | 30          | 80.0   |
```

The step vocabulary is fixed:

| Step | Adapter call |
| --- | --- |
| `Given the context "<id>"` | `setContext(id)`, followed by one `set` per fact that selects the context (its `when`, including inherited ones) |
| `And "<key>" is <value>` | `set(key, value)`, one per fact of the example's `given` |
| `When the action "<action>" is performed` | `perform(action)` (omitted when the example has no `when`) |
| `Then "<key>" should be <value>` | deep strict equality of `await get(key)` and `value` |

Keys and values are JSON literals: strings in double quotes, numbers bare
(`120.0` and `120` are the same number), `true`, `false`, `null`, arrays and
objects. Numbers are compared exactly, with no tolerance: a rounding rule is a
business rule and belongs in the spec. Examples of a rule with the same shape
(same `given` keys, action and `then` keys) share one outline, one row each.
A `then` key that is also a `given` key gets the column `then <key>`.

### The adapter contract (TypeScript, `cucumber-js` runner)

`tai gen-tests` writes, all locked:

- `tests/spec/<F>.feature`
- `tests/spec/steps.ts`: the step definitions of the vocabulary above
- `tests/spec/tai-contract.ts`: the adapter's types
- `tests/spec/<F>.invariants.test.ts`: the property tests (`node:test` + fast-check)

The project writes one file, at a fixed path, `tests/tai-adapter.ts`
(`--init-adapter` writes a template). It exports:

```ts
export const adapter: Adapter = {
  reset() {},                // before every scenario
  setContext(context) {},    // "contract.prorated"
  set(key, value) {},        // a context fact or a `given` fact
  perform(action) {},        // call the REAL code
  get(key) {},               // what the real code produced
};
export const invariants: Invariants = {
  "R-REFUND-001": {
    arbitrary: fc.record({ order: fc.string(), refunds_executed: fc.nat(3) /* ... */ }),
    holds: (facts, context) => /* run the real code; return whether the invariant held */ true,
  },
};
```

For each invariant and each feature context, the generated property test
runs `fc.assert(fc.asyncProperty(arbitrary, facts => holds(facts, context)))`,
trying the rule's example `given` facts first; `false` or a throw fails, and
fast-check prints the seed and the shrunk counterexample. A missing entry
fails with `tests/tai-adapter.ts must export invariants["R-..."]`.

The adapter is the one place an agent could cheat (assert nothing, hardcode
the expected outputs, skip the real code), so `/tai:verify` has the
`tai-verifier` review it line by line. Keep it thin: mapping only.

The generated imports keep the `.ts` extension, so Node (>= 22.18) runs the
files directly with its built-in type stripping, and `tsc` checks them with
`allowImportingTsExtensions`. Other stacks can reuse the `.feature` files with
`--runner none` and their own step definitions for the same vocabulary.

### Running them

```yaml
# spec/tai.yaml
tests:
  runner: cucumber-js           # or none: .feature files only
  commands:                     # run from the project dir, in order
    - npx tsc --noEmit
    - npx cucumber-js
    - node --test tests/spec/*.invariants.test.ts
```

With `tests:` set, `tai start` regenerates the feature's tests (so the agent
always starts from the current locked ones), `tai test` runs them, and the
Stop hook runs them for the active feature. Without it, nothing is generated
or run implicitly; `tai gen-tests` still works on demand.

[`examples/refunds`](examples/refunds) is the reference: `src/refund.ts`
implements the three rules, `tests/tai-adapter.ts` is its adapter, and
`tests/spec/` is generated. To run it:

```sh
cd examples/refunds
npm ci
npx cucumber-js && node --test tests/spec/*.invariants.test.ts
# or, from the repository root: tai --spec examples/refunds/spec test F-007
```

## Claude Code plugin

The plugin lives in [`plugin/`](plugin). Skills, run in this order:

| Skill | Does |
| --- | --- |
| `/tai:extract` | Mines rules from code, docs, tickets or interviews into `draft` rules with `source`, examples and open questions |
| `/tai:feature` | Turns a request into `spec/features/F-xxx.yaml`, runs the feature gate and lists the gaps as questions |
| `/tai:review-spec` | Walks the human through conflicts, gaps, open questions and drafts, one decision at a time; records approvals with `tai approve` |
| `/tai:implement F-xxx` | `tai start`, then codes from `.tai/context/F-xxx.md` only, tagging code with `@rule R-...`; on the test side writes only `tests/tai-adapter.ts`, until `tai test` passes |
| `/tai:verify F-xxx` | Feature check, `tai test`, then the read-only `tai-verifier` subagent: per-rule verdicts with file:line evidence, and a line-by-line review of the adapter |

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
| Active feature, `tests:` configured, generated tests out of date or a test command fails | block once; the reason has the failing command and the tail of its output (last 60 lines, about 6 KB) |
| No active feature, `tai check` has errors | block once |
| Already continuing because of this hook (`stop_hook_active`) | allow, to avoid loops on issues only a human can fix |

The Stop hook's timeout is 300 seconds (`plugin/hooks/hooks.json`), to
leave room for the test commands. If they take longer, Claude Code stops
the hook and lets Claude stop without a decision: keep `tests.commands` to
the feature's generated tests, or raise the timeout.

### Limits

- The Bash screen is best effort: a shell command can always write a file in
  a way the hook does not recognise. The hooks keep an honest agent on the
  path; they are not a sandbox.
- Hooks only see Claude's tool calls. Humans edit files directly.
- Generated tests are only as strong as the examples in the spec and the
  adapter. The verifier reviews the adapter, but a human should too.
- The backstop is CI: run `tai check` (and `tai check --feature`,
  `tai gen-tests --check` and the tests for the features a change
  implements) on every pull request, and protect `spec/` and the generated
  dirs with code owners so approvals are reviewed.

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
      - run: tai gen-tests F-007 --check   # for each implemented feature
```

This repository's own CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml))
runs fmt, clippy and the Rust tests; `tai check --strict` and the feature gate
on the example; `tai gen-tests F-007 --check`; JSON Schema drift; the plugin
manifests and shellcheck; and a `typescript-example` job (Node 24, `npm ci`,
`tsc`, cucumber-js, the property tests).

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
