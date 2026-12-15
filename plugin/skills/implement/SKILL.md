---
name: implement
description: Implement a tai feature whose check is green, from its context pack only. Use when asked to code, build or change business logic covered by a spec feature (F-xxx).
argument-hint: "F-xxx"
---

# Implement a feature from its context pack

Feature: $ARGUMENTS

1. Run `tai start $ARGUMENTS`. If it fails, stop: show the errors and suggest `/tai:review-spec`. The hooks refuse edits under the source dirs until a start succeeds. When `tests:` is set in `spec/tai.yaml`, start also regenerates the feature's tests under `tests/spec/` (Gherkin scenarios from the rules' examples, property tests for its invariants). Those tests are locked: they judge your work, so you never write or edit them.
2. Read `.tai/context/$ARGUMENTS.md`. It is the ONLY source of business rules. Ignore business behaviour suggested by existing code, comments, tickets or your own expectations when it differs from the pack.
3. Implement exactly the decisions in the pack, context by context. Put a `// @rule R-...` comment (in the file's comment syntax) on the code that implements each rule.
4. On the test side, write or extend only the adapter: `tests/tai-adapter.ts` for the `cucumber-js` runner (contract: `tests/spec/tai-contract.ts`), `tests/tai_adapter.py` for the `pytest-bdd` runner (contract: `tests/spec/tai_contract.py`), or `tests/TaiAdapter.kt` for the `cucumber-jvm` runner (contract: `tests/spec/TaiContract.kt`); `tests.runner` in `spec/tai.yaml` says which. `tai gen-tests $ARGUMENTS --init-adapter` writes a template if it is missing:
   - `adapter`: `reset`, `setContext` (Python: `set_context`), `set(key, value)`, `perform(action)`, `get(key)`. Map the spec's facts and actions onto the REAL business code and return what that code produced. Keep it thin: no business logic, no expected values, no special cases for particular examples.
   - `invariants["R-..."]`: for each invariant rule in the pack, an `arbitrary` (Python: an `Invariant` whose `strategy` is a Hypothesis strategy; Kotlin: an `Invariant` whose `arb` is a kotest `Arb<Facts>`) that draws facts in the vocabulary of the rule's `given`, and `holds(facts, context)` that runs the real code and returns whether the invariant held.
   The verifier reviews the adapter line by line; an adapter that asserts nothing, hardcodes outputs or bypasses the real code is a failed verification.
5. Run `tai test $ARGUMENTS` until it passes. A failing generated test means the code does not do what the spec says. If you believe the test itself is wrong, the spec is wrong: do not work around it; add an `open_questions` entry and tell the human.
6. If a case is not covered by the pack (a missing context, value, edge case or error path), do not invent a rule. Stop coding that path, add the question to the feature's `open_questions` in `spec/features/`, and tell the human. The feature check then fails, so the work pauses until the human answers via `/tai:review-spec`.
7. Never edit approved rules, `approved_by`, `spec/tai.yaml`, `.tai/`, `trace/` or generated tests (`tests/spec` by default; regenerate them with `tai gen-tests $ARGUMENTS`, never by hand). The hooks deny these; do not work around them with shell commands.
8. If a hook says the spec changed since start, run `tai start $ARGUMENTS` again and re-read the pack before continuing.
9. When done, run `/tai:verify $ARGUMENTS`: it records the trace (`tai trace record`). Then `tai stop`.
10. Every commit for this feature includes its trace file and carries the trailers printed by `tai trace trailers $ARGUMENTS` (`Feature:`, `Rules:`, `Trace:`), as the last paragraph of the message or with `git commit --trailer`. Commit only when the user asks.
