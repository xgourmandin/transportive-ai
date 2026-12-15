---
name: verify
description: Verify an implemented tai feature against its context pack - feature check, the tests generated from the spec, and an independent per-rule review (including the test adapter) by the tai-verifier subagent - then record the trace and give the commit trailers. Use after implementing a feature or before merging it.
argument-hint: "F-xxx"
---

# Verify a feature

Feature: $ARGUMENTS

1. Run `tai check --feature $ARGUMENTS`. If it fails, report the errors and stop.
2. Run `tai test $ARGUMENTS`: it checks the generated tests under `tests/spec/` are current (`tai gen-tests --check`), then runs the `tests.commands` of `spec/tai.yaml` (the Gherkin scenarios and the invariants' property tests). Report failures with their output. If `tests:` is not configured, run the project's usual tests instead and say that no tests were generated from the spec.
3. Make sure the context pack is current: if `.tai/context/$ARGUMENTS.md` is missing or `tai status` says the spec changed, run `tai start $ARGUMENTS` (only tai writes `.tai/`).
4. Launch the `tai-verifier` subagent. Give it only:
   - the context pack path: `.tai/context/$ARGUMENTS.md`
   - the diff to review: the git range or command (for example `git diff main...HEAD`, or `git diff` for uncommitted work)
   - the adapter path, `tests/tai-adapter.ts`, `tests/tai_adapter.py` or `tests/TaiAdapter.kt`, if it exists
   Do not pass your reasoning, plan or summary of the implementation: the verifier must judge the code against the pack alone.
5. Report the verifier's tables as returned (rules; adapter findings), then the untagged spec-relevant code it found. Any `violated` or `not evidenced` rule, and any adapter finding, is a finding to fix (via `/tai:implement`) or a question for the human, not something to explain away. Passing generated tests do not outweigh an adapter finding: a hollow adapter makes them pass without testing anything.
6. Record the trace, only if every rule is `satisfied`, there is no adapter finding and `tai test` passed:
   - Save the verdicts JSON block the verifier returned (an array of `{"rule", "verdict", "evidence"}`), unchanged, to a temporary file outside the project (for example `/tmp/tai-verdicts-$ARGUMENTS.json`). Never edit a verdict.
   - Run `tai trace record $ARGUMENTS --verdicts /tmp/tai-verdicts-$ARGUMENTS.json`. It re-runs the feature gate and the tests, scans the `@rule` tags and writes `trace/$ARGUMENTS/<stamp>-<hash>.json`. Only tai writes `trace/`: never create, edit or delete a trace yourself (the hooks deny it).
   - If it refuses, report why; do not use `--allow-failing` unless the human asks to record a known failure.
7. Show the trailers it printed (also `tai trace trailers $ARGUMENTS`) and say that the commit for this feature must include the trace file and carry them, for example `git commit --trailer "Feature: F-007" --trailer "Rules: R-..., R-..." --trailer "Trace: trace/F-007/<file>.json"` or by pasting them as the last paragraph of the message. Commit only if the user asked you to.
