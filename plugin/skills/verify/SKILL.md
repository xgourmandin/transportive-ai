---
name: verify
description: Verify an implemented tai feature against its context pack - feature check, project tests, and an independent per-rule review by the tai-verifier subagent. Use after implementing a feature or before merging it.
argument-hint: "F-xxx"
---

# Verify a feature

Feature: $ARGUMENTS

1. Run `tai check --feature $ARGUMENTS`. If it fails, report the errors and stop.
2. Run the project's tests (the usual command for this repository). Report failures.
3. Make sure the context pack is current: if `.tai/context/$ARGUMENTS.md` is missing or `tai status` says the spec changed, run `tai start $ARGUMENTS` (only tai writes `.tai/`).
4. Launch the `tai-verifier` subagent. Give it only:
   - the context pack path: `.tai/context/$ARGUMENTS.md`
   - the diff to review: the git range or command (for example `git diff main...HEAD`, or `git diff` for uncommitted work)
   Do not pass your reasoning, plan or summary of the implementation: the verifier must judge the code against the pack alone.
5. Report the verifier's table as returned (rule, verdict, evidence), then the untagged spec-relevant code it found. Any `violated` or `not evidenced` rule is a finding to fix (via `/tai:implement`) or a question for the human, not something to explain away.

Phase 3 will add generated Gherkin and property tests to this step.
