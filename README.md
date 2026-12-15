# Transportive AI

[![CI](https://github.com/xgourmandin/transportive-ai/actions/workflows/ci.yml/badge.svg)](https://github.com/xgourmandin/transportive-ai/actions/workflows/ci.yml)

Tooling for agentic development where business rules are explicit, checked
before any code is written, and carried unchanged to the coding agent.

The idea: AI coding goes wrong less because of weak prompts than because
business rules stay implicit. Here they live in a semiformal YAML spec. A
deterministic engine, `tai`, rejects missing or conflicting rules, and it
hands the agent a context pack: the exact rules for each context of a feature.

Status: **phase 4**: spec format and engine (phase 1), a Claude Code plugin
whose hooks make the process binding (phase 2), tests generated from the
spec (phase 3): Gherkin scenarios from the rules' examples and property tests
for invariants, in TypeScript, Python or Kotlin, with reference
implementations in all three, and
traceability (phase 4): every verified change leaves a trace record, so when
a rule changes `tai impact` lists the code, tests and features to look at
again.

The process the plugin enforces:

- The AI never decides what "correct" means. Humans approve rules.
- Code is written only for a feature whose `tai check --feature` is green,
  from that feature's context pack.
- The implementing agent never writes the tests that judge it: they are
  generated from the spec. Its only test code is a small adapter that the
  verifier reviews.
- Every verified change leaves a trace: the rules, the code tagged with
  them, the tests and their results, the verifier's verdicts. Commits carry
  `Feature:`, `Rules:` and `Trace:` trailers.
- Hooks enforce this mechanically; skills explain it to the agent.

## Install

Every release (`vX.Y.Z` tag) publishes, on the
[releases page](https://github.com/xgourmandin/transportive-ai/releases):

| Asset | What it is |
| --- | --- |
| `tai-vX.Y.Z-x86_64-unknown-linux-musl.tar.gz` | Linux x86_64, static binary |
| `tai-vX.Y.Z-aarch64-unknown-linux-musl.tar.gz` | Linux arm64, static binary |
| `tai-vX.Y.Z-aarch64-apple-darwin.tar.gz` | macOS Apple Silicon |
| `tai-vX.Y.Z-x86_64-apple-darwin.tar.gz` | macOS Intel |
| `tai-vX.Y.Z-x86_64-pc-windows-msvc.zip` | Windows x86_64 |
| `tai-plugin-vX.Y.Z.zip` | The Claude Code plugin, same version |
| `install.sh` | Installer for Linux and macOS |
| `SHA256SUMS` | Checksums of all of the above |

The CLI and the plugin share one version. Install the same version of both.

### 1. The `tai` CLI

The plugin's hooks call `tai`, so install it first.

**Linux and macOS, with the installer.** It picks the right archive,
checks it against `SHA256SUMS` and installs `tai` to `~/.local/bin` (or
`--dir DIR`, or `$TAI_INSTALL_DIR`):

```sh
curl -fsSL https://github.com/xgourmandin/transportive-ai/releases/latest/download/install.sh | sh
# a specific version:
curl -fsSL https://github.com/xgourmandin/transportive-ai/releases/download/v0.5.0/install.sh | sh -s -- --version v0.5.0
```

**By hand** (any OS): download your platform's archive and `SHA256SUMS`,
check, unpack, and put `tai` on your `PATH`:

```sh
curl -fLO https://github.com/xgourmandin/transportive-ai/releases/download/v0.5.0/tai-v0.5.0-aarch64-apple-darwin.tar.gz
curl -fLO https://github.com/xgourmandin/transportive-ai/releases/download/v0.5.0/SHA256SUMS
grep aarch64-apple-darwin SHA256SUMS | shasum -a 256 --check   # Linux: sha256sum --check
tar -xzf tai-v0.5.0-aarch64-apple-darwin.tar.gz
mv tai ~/.local/bin/
tai --version
```

On Windows, unzip `tai.exe` into a folder on your `PATH`. The plugin's hooks
run through `sh`, so Claude Code on Windows needs Git for Windows (Git Bash).

**From source** (needs Rust):

```sh
cargo install --git https://github.com/xgourmandin/transportive-ai tai
# or, from a clone:
cargo install --path tai
```

The hooks look for `tai` on `PATH`, then in `~/.local/bin` and
`~/.cargo/bin`. Set `TAI_BIN` to use a binary elsewhere.

### 2. The Claude Code plugin

From the marketplace in this repository, pinned to the release that matches
your `tai`:

```
/plugin marketplace add xgourmandin/transportive-ai#v0.5.0
/plugin install tai@transportive-ai
```

Leave out `#v0.5.0` to follow `main` instead. To move to a new release,
remove the marketplace and add it again at the new tag, or, if you follow
`main`, run `/plugin marketplace update transportive-ai`. Each release bumps
the plugin's `version`, which is how Claude Code notices the update.

Or, without the marketplace, use the zip from the release:

```sh
curl -fLO https://github.com/xgourmandin/transportive-ai/releases/download/v0.5.0/tai-plugin-v0.5.0.zip
unzip tai-plugin-v0.5.0.zip -d ~/.claude/tai-plugin
claude --plugin-dir ~/.claude/tai-plugin
```

### 3. Your repository

Add [`plugin/templates/CLAUDE.md`](plugin/templates/CLAUDE.md) to your
repository's `CLAUDE.md`, and add `.tai/` to `.gitignore` (tai also writes a
`.tai/.gitignore` itself). Commit `trace/`: trace records are part of the
history.

### Releasing (maintainers)

```sh
scripts/version.sh set 0.5.0        # tai/Cargo.toml, Cargo.lock and plugin.json
git commit -am "Release 0.5.0"
git tag v0.5.0
git push origin main v0.5.0
```

The [release workflow](.github/workflows/release.yml) checks that the tag
matches both versions and runs the tests. It then builds the five binaries
and publishes the release with the plugin zip, `install.sh` and
`SHA256SUMS`. A tag with a suffix, such as `v0.5.0-rc.1`, is published as a
pre-release. CI also fails if the CLI and plugin versions drift apart.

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
  trace: trace            # trace records: written only by `tai trace record`
```

## Commands

| Command | Does |
| --- | --- |
| `tai check` | Checks the whole spec: schema, ids, references, cycles, examples, approvals, conflicts, invariant overrides, transitions |
| `tai check --feature F-007` | Gates one feature before coding. Also checks gaps, unapproved or uncited rules and open questions, and prints the coverage matrix |
| `tai resolve F-007` | Writes the context pack (Markdown or `--format json`). Refuses if the feature check fails |
| `tai start F-007` | Gates the feature; if green, writes the context pack to `.tai/context/F-007.md`, regenerates F-007's tests if `tests:` is configured, and makes F-007 the active feature (`.tai/active.json`: feature, spec hash, start time) |
| `tai gen-tests F-007` | Writes F-007's tests into the first `generated` dir: `F-007.feature`, plus the runner files (see [Generated tests](#generated-tests)). `--check` writes nothing and exits 1 if the files on disk differ (CI drift check). `--runner cucumber-js\|pytest-bdd\|cucumber-jvm\|none` overrides `tests.runner`. `--init-adapter` writes an adapter template (`tests/tai-adapter.ts`, `tests/tai_adapter.py` for pytest-bdd, or `tests/TaiAdapter.kt` for cucumber-jvm) if there is none. Refuses if the feature check fails |
| `tai test [F-007]` | Runs `gen-tests --check`, then each `tests.commands` entry from the project dir, streaming output; exit 1 on any failure. Defaults to the active feature |
| `tai stop` | Clears the active feature |
| `tai status` | Shows the active feature, whether its check is still green and whether the spec changed since start |
| `tai trace record [F-007]` | Gates the feature, runs its tests (as `tai test`), scans the `@rule` tags and writes a trace record to `trace/F-007/` (see [Traceability](#traceability)). `--verdicts FILE` (or `-` for stdin) adds the verifier's verdicts. Refuses failing or stale tests and verdicts other than `satisfied` unless `--allow-failing`. Defaults to the active feature |
| `tai trace trailers [F-007]` | Prints the commit trailers (`Feature:`, `Rules:`, `Trace:`) of the feature's latest trace; exit 1 if there is none or it is stale |
| `tai trace verify [--since REF]` | For CI: exit 1 on stale or unreadable traces and on `@rule` tags naming unknown rules; with `--since`, also on files changed since the merge base of `REF` and HEAD that carry `@rule` tags no new trace covers |
| `tai impact R-X` | Lists the features citing or governed by the rule, its `@rule` tags (file:line), the generated scenarios and property tests, and the traces that include it, each `current` or `stale`. `--format json` too. Exit 0 |
| `tai approve R-X --by NAME` | Approves a rule: sets `status: approved` and adds `NAME` to `approved_by`. Checks `NAME` against the domain's approvers. For humans |
| `tai hook pre-tool-use` / `tai hook stop` | Claude Code hook handlers: read the hook event JSON on stdin, print the decision JSON |
| `tai schema` | Writes the JSON Schemas (spec files and trace files) |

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
  examples alone, so each invariant also gets a property test (fast-check
  in TypeScript, Hypothesis in Python, kotest in Kotlin), run in every
  context and seeded
  with the rule's examples.
- **Three stacks.** The `cucumber-js` runner targets TypeScript, the
  `pytest-bdd` runner targets Python and the `cucumber-jvm` runner targets
  Kotlin (JVM); all drive the same `.feature` files through the same
  adapter contract.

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

### The adapter contract (Python, `pytest-bdd` runner)

`tai gen-tests` writes, all locked:

- `tests/spec/<F>.feature` (the same file as for TypeScript)
- `tests/spec/conftest.py`: the step definitions of the vocabulary, as
  pytest-bdd steps; it resets the adapter before every scenario and registers
  the scenario tags as pytest markers (`pytest -m contract.prorated` works,
  and so does `--strict-markers`)
- `tests/spec/tai_contract.py`: the adapter's types (`Adapter`, `Invariant`)
  and the helpers the generated tests share
- `tests/spec/test_<F>.py`: binds the `.feature` file with `scenarios()`
- `tests/spec/test_<F>_invariants.py`: the property tests (pytest + Hypothesis)

The project writes `tests/tai_adapter.py` (`--init-adapter` writes a
template). The generated `conftest.py` puts `tests/` and `tests/spec/` on
`sys.path`, so the adapter imports `tai_contract` directly. It exports:

```python
from hypothesis import strategies as st
from tai_contract import Invariant

class _Adapter:
    def reset(self): ...                # before every scenario
    def set_context(self, context): ... # "contract.prorated"
    def set(self, key, value): ...      # a context fact or a `given` fact
    def perform(self, action): ...      # call the REAL code
    def get(self, key): ...             # what the real code produced

adapter = _Adapter()
invariants = {
    "R-REFUND-001": Invariant(
        strategy=st.fixed_dictionaries({"order": st.text(min_size=1), "refunds_executed": st.integers(0, 3)}),
        holds=lambda facts, context: True,  # run the real code; return whether the invariant held
    ),
}
```

Any adapter method may be `async`. `Then` compares with strict JSON
equality, as in TypeScript: `120 == 120.0`, but `True != 1` and `0 != None`.
For each invariant and each context, the generated test runs `holds` on the
rule's example `given` facts, then under `hypothesis.given(strategy)`;
`False` or a raise fails, and Hypothesis prints the shrunk counterexample.
The generated tests need `pytest`, `pytest-bdd` (8 or later, for `Rule:`)
and `hypothesis`.

### The adapter contract (Kotlin, `cucumber-jvm` runner)

`tai gen-tests` writes, all locked, all in package `tai`:

- `tests/spec/<F>.feature` (the same file as for TypeScript)
- `tests/spec/TaiSteps.kt`: the step definitions of the vocabulary, as
  Cucumber-JVM steps; it resets the adapter before every scenario
- `tests/spec/TaiContract.kt`: the adapter's types (`Adapter`, `Invariant`,
  `Facts`) and the helpers the generated tests share (a JSON literal parser,
  strict equality, the property check)
- `tests/spec/TaiCucumberTest.kt`: a JUnit Platform suite that runs the
  `.feature` files of the generated directory with the Cucumber engine
- `tests/spec/<F>InvariantsTest.kt` (`F_007InvariantsTest.kt`): the
  property tests (JUnit dynamic tests + kotest-property)

The project writes `tests/TaiAdapter.kt` (`--init-adapter` writes a
template), in package `tai`, and its build compiles `tests/` as test sources
(Gradle: `kotlin { sourceSets { test { kotlin.srcDir("tests") } } }`). It
declares:

```kotlin
package tai

class ProjectAdapter : Adapter {
    override fun reset() {}                         // before every scenario
    override fun setContext(context: String) {}     // "contract.prorated"
    override fun set(key: String, value: Any?) {}   // a context fact or a `given` fact
    override fun perform(action: String) {}         // call the REAL code
    override fun get(key: String): Any? = null      // what the real code produced
}

val adapter: Adapter = ProjectAdapter()
val invariants: Map<String, Invariant> = mapOf(
    "R-REFUND-001" to Invariant(
        Arb.bind(Arb.string(1..20), Arb.int(0..3)) { order, n -> mapOf("order" to order, "refunds_executed" to n) },
    ) { facts, context -> true /* run the real code; return whether the invariant held */ },
)
```

Values reach the adapter as the JSON literal parser reads them: `null`,
`Boolean`, `Long` for integers (`BigInteger` past `Long`), `Double` for
numbers with a fraction or an exponent, `String`, `List` and `Map`. `Then`
compares with strict JSON equality: numbers by value whatever their type
(`120L` equals `120.0`), but `true` never equals `1` and `0` never equals
`null`. For each invariant and each context, the generated test runs `holds`
on the rule's example `given` facts, then on 100 draws of `arb`; `false` or a
throw fails, and kotest prints the seed and the shrunk counterexample. The
generated tests need `cucumber-java`, `cucumber-junit-platform-engine`,
`junit-platform-suite`, `junit-jupiter` and `kotest-property`, and run on the
JUnit Platform with the project directory as working directory (Gradle's and
Maven's default).

### Running them

```yaml
# spec/tai.yaml
tests:
  runner: cucumber-js           # or pytest-bdd (Python), cucumber-jvm (Kotlin), or none: .feature files only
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

[`examples/refunds-python`](examples/refunds-python) is the same feature in
Python, from the same spec (its `spec/` links to the TypeScript example's
rules, contexts, transitions and features; only `spec/tai.yaml` differs, with
`runner: pytest-bdd` and `python -m pytest`). `src/refunds.py` implements the
rules and `tests/tai_adapter.py` is its adapter:

```sh
cd examples/refunds-python
pip install -r requirements.txt
python -m pytest
# or, from the repository root: tai --spec examples/refunds-python/spec test F-007
```

[`examples/refunds-kotlin`](examples/refunds-kotlin) is the same feature in
Kotlin, again from the same spec (`runner: cucumber-jvm` and
`./gradlew test`). `src/main/kotlin/refunds/Refunds.kt` implements the rules
and `tests/TaiAdapter.kt` is its adapter; `build.gradle.kts` pins the test
dependencies. It needs JDK 21:

```sh
cd examples/refunds-kotlin
./gradlew test
# or, from the repository root: tai --spec examples/refunds-kotlin/spec test F-007
```

## Traceability

Every verified change leaves a trace record, so that when a rule changes you
can list the code, tests and features to look at again.

### Rule fingerprints

A rule's fingerprint is the first 16 hex digits of the SHA-256 of the
canonical JSON of its meaning: `statement` (whitespace-normalized), `kind`,
`applies_in` (as a set), `decision`, `examples` and `precedence`. Keys are
sorted and `120.0` equals `120`. `status`, `approved_by`, `source` and
`domain` are left out: approving or re-sourcing a rule does not change what
the code must do. Unlike the spec hash, a fingerprint changes only when
*that* rule's meaning does.

### `@rule` tags

Code that implements a rule carries `@rule <ID>` in a comment, in any
comment syntax (`// @rule R-REFUND-003: ...`, `# @rule R-1`). tai scans the
source dirs (`paths.source`) for `@rule` followed by whitespace and a token;
trailing punctuation (`R-1:` or `R-1,`) is dropped when the token is not
itself a rule id. One id per tag: repeat the tag for several rules. It skips
`node_modules`, `target`, `.git`, `.tai`, the generated and trace dirs, files
over 2 MiB and non-UTF-8 files. A tag naming no rule is a warning
(`W-UNKNOWN-TAG`) in `tai check` and an error in `tai trace verify`.

### Trace records

`tai trace record F-007 --verdicts verdicts.json` (run by `/tai:verify`):

1. gates the feature (`tai check --feature`): no trace for a failing feature;
2. runs its tests as `tai test` does, recording each command;
3. scans the tags and the feature's generated tests;
4. writes `trace/F-007/<YYYYMMDDTHHMMSSZ>-<hash>.json`, where `<hash>` is
   the start of the SHA-256 of the file's content. File names sort by
   recording time; the last one is the feature's *latest* trace.

It refuses (exit 1, nothing written) when the tests fail or are out of
date, when a verdict is `violated` or `not evidenced`, or when verdicts are
given but a governing rule has none. `--allow-failing` records the trace
anyway with `"ok": false` (for the record of a known failure: `tai trace
verify` then warns `W-TRACE-FAILING`). A verdict for a rule that does not
govern the feature, or two for one rule, is a usage error (exit 2).

```json
{
  "schema": 1,
  "feature": "F-007",
  "intent": "Expose POST /orders/{id}/refund",
  "contexts": ["contract.standard", "contract.prorated", "contract.prorated.used_up"],
  "spec_hash": "79bde885...",
  "recorded_at": "2026-12-10T11:07:06Z",
  "parent_commit": "acf18b24...",
  "ok": true,
  "rules": [
    {
      "id": "R-REFUND-003",
      "kind": "contextual",
      "fingerprint": "dcefdfd601251cdf",
      "tags": ["src/refund.ts:53"],
      "scenarios": [
        { "location": "tests/spec/F-007.feature:70", "name": "R-REFUND-003 example 1 in contract.prorated" }
      ]
    }
  ],
  "tests": {
    "result": "passed",
    "commands": [
      { "command": "npx tsc --noEmit", "result": "passed", "exit_code": 0 }
    ]
  },
  "verdicts": [
    { "rule": "R-REFUND-003", "verdict": "satisfied", "evidence": "src/refund.ts:53 - ..." }
  ]
}
```

`rules` lists every rule governing the feature (as `tai resolve` computes
it); `scenarios` are the generated Gherkin scenarios tagged `@<RULE>` and,
for invariants, the property test. `tests.result` is `passed`, `failed`,
`stale` or `not_configured`; each command is `passed`, `failed` or `not_run`
(after a failure). `verdicts` is `null` without `--verdicts`. Paths are
relative to the project directory (the parent of `spec/`). The JSON Schema
is [`schema/trace.schema.json`](schema/trace.schema.json).

### Commit trailers

A trace is written *before* the commit that carries it, so it cannot name
that commit. It records the commit it was made on (`parent_commit`, from
`git rev-parse HEAD`), and the commit links to the trace with trailers:

```
$ tai trace trailers F-007
Feature: F-007
Rules: R-REFUND-001, R-REFUND-002, R-REFUND-003, R-REFUND-004, R-REFUND-005
Trace: trace/F-007/20261210T110706Z-63a76064bf7a.json
```

Add the trace file to the commit and end its message with these lines (or
`git commit --trailer "Feature: F-007" --trailer ...`). So a trace leads to
its commit (`git log --diff-filter=A -- <trace>`, or the child of
`parent_commit`), and a commit to its trace (`git log
--format='%(trailers:key=Trace,valueonly)'`); `git log --grep 'Rules:.*R-REFUND-003'`
lists the commits that implemented a rule. A content-hashed file name
keeps concurrent branches from colliding.

### Impact and stale features

```
$ tai --spec examples/refunds/spec impact R-REFUND-003
R-REFUND-003: Prorated contracts refund the unused share of the period.
fingerprint: dcefdfd601251cdf

Features:
  F-007 (cites, governed): current, latest trace trace/F-007/20261210T110706Z-63a76064bf7a.json

Source tags:
  src/refund.ts:53

Generated tests:
  tests/spec/F-007.feature:70  R-REFUND-003 example 1 in contract.prorated

Traces:
  trace/F-007/20261210T110706Z-63a76064bf7a.json (F-007, recorded 2026-12-10T11:07:06Z, latest): current (fingerprint dcefdfd601251cdf)
```

A feature is **stale** when its latest trace no longer matches the spec: a
recorded rule's fingerprint changed, a recorded rule was removed, a rule now
governs the feature that the trace does not have (or the reverse), or the
feature itself is gone. Older traces are history and are never judged.

- `tai check` (and `tai check --feature F`) warns `W-STALE`, naming the
  rules. It stays a warning even for the feature gate, which must stay open
  so the feature can be re-implemented; `--strict` fails on it.
- `tai trace verify` makes it an error (`E-STALE`), and `tai trace trailers`
  refuses a stale trace.
- The fix is to re-verify (`/tai:verify F`) and record a new trace.

### CI drift check

`tai trace verify` fails (exit 1) on:

| Code | When |
| --- | --- |
| `E-STALE` | A feature's latest trace is stale (see above) |
| `E-TRACE` | A trace file cannot be read, has another schema version, or is not in a directory named after its feature |
| `E-UNKNOWN-TAG` | An `@rule` tag names no rule of the spec |
| `E-UNTRACED` | With `--since REF`: a file in a source dir changed between the merge base of `REF` and HEAD (or in the working tree, or untracked) carries `@rule` tags for rules that no trace added since that merge base includes |

`--since` needs git and the base commit: in GitHub Actions use
`actions/checkout` with `fetch-depth: 0`. Without git (or outside a work
tree) the `--since` part is skipped with a note; an unknown ref is an error
(exit 2).

```yaml
      - uses: actions/checkout@v4
        with: { fetch-depth: 0 }
      # ...
      - run: tai trace verify
      - run: tai trace verify --since "origin/$BASE_REF"
        if: github.event_name == 'pull_request'
        env: { BASE_REF: "${{ github.base_ref }}" }
```

### The example's trace

[`examples/refunds/trace/F-007/`](examples/refunds/trace/F-007) holds a real
trace of F-007, recorded with
`tai --spec examples/refunds/spec trace record F-007 --verdicts examples/refunds/verdicts/F-007.json`
(the tests really ran). **The verdicts file
[`examples/refunds/verdicts/F-007.json`](examples/refunds/verdicts/F-007.json)
was written for this demonstration**, to stand for what the `tai-verifier`
returns; in a real project the verdicts come from `/tai:verify` and are not
committed separately.

## Claude Code plugin

The plugin lives in [`plugin/`](plugin). Skills, run in this order:

| Skill | Does |
| --- | --- |
| `/tai:extract` | Mines rules from code, docs, tickets or interviews into `draft` rules with `source`, examples and open questions |
| `/tai:feature` | Turns a request into `spec/features/F-xxx.yaml`, runs the feature gate and lists the gaps as questions |
| `/tai:review-spec` | Walks the human through conflicts, gaps, open questions and drafts, one decision at a time; records approvals with `tai approve` |
| `/tai:implement F-xxx` | `tai start`, then codes from `.tai/context/F-xxx.md` only, tagging code with `@rule R-...`; on the test side writes only `tests/tai-adapter.ts`, until `tai test` passes |
| `/tai:verify F-xxx` | Feature check, `tai test`, then the read-only `tai-verifier` subagent: per-rule verdicts with file:line evidence, and a line-by-line review of the adapter. If all is green, `tai trace record` with the verdicts, and the commit trailers |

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
| Edit/Write under the trace dir (`trace/`) | deny: only `tai trace record` writes it |
| Edit/Write under a `source` dir | deny unless a feature is active (`tai start`), its feature check is green now, and the spec is unchanged since start (else: rerun `tai start`) |
| Edit/Write of `spec/rules/*.yaml` | the file is compared before and after the edit. deny if an `approved` rule changes or disappears, or if a rule becomes `approved` or gains `approved_by`. Drafts are free. An edit that leaves the file unparseable is allowed with a note (`tai check` reports it) |
| Edit/Write of `spec/tai.yaml` | ask: the approval policy is the human's |
| Bash running `tai approve` | ask: the human confirms the approval in the permission prompt |
| Bash writing into `.tai/`, a `generated` dir, the trace dir or `spec/rules/` (redirection, `sed -i`, `perl -i`, `tee`, `cp`, `mv`, `rm`, ...) | deny (best effort) |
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
- Traces record what tai saw: tags are comments, so untagged code is
  invisible to `tai impact` (the verifier lists untagged spec-relevant code),
  and verdicts are only as good as the verifier's review.
- The backstop is CI: run `tai check` (and `tai check --feature`,
  `tai gen-tests --check`, `tai trace verify` and the tests for the features
  a change implements) on every pull request, and protect `spec/` and the generated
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
      - run: tai trace verify
```

This repository's own CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml))
runs fmt, clippy and the Rust tests; `tai check --strict` and the feature gate
on the example; `tai gen-tests F-007 --check`; `tai trace verify` (and
`--since` the base branch on pull requests, with full history); JSON Schema drift; the plugin
manifests and shellcheck; a `typescript-example` job (Node 24, `npm ci`,
`tsc`, cucumber-js, the property tests); and a `python-example` job (Python
3.13, pytest-bdd scenarios and Hypothesis properties); and a `kotlin-example`
job (JDK 21, Gradle, Cucumber-JVM scenarios and kotest properties). The Python
and Kotlin examples' `gen-tests --check` run with the spec checks.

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
| `W-STALE` | A feature's latest trace no longer matches its rules (`tai check`; an unreadable trace is reported here too) |
| `W-UNKNOWN-TAG` | An `@rule` tag names no rule (`tai check`) |
| `E-STALE`, `E-TRACE`, `E-UNKNOWN-TAG`, `E-UNTRACED`, `W-TRACE-FAILING` | `tai trace verify` (see [CI drift check](#ci-drift-check)) |
| `W-REDUNDANT`, `W-UNUSED` | Warnings |
