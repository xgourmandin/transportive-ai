---
name: implement
description: Implement a tai feature whose check is green, from its context pack only. Use when asked to code, build or change business logic covered by a spec feature (F-xxx).
argument-hint: "F-xxx"
---

# Implement a feature from its context pack

Feature: $ARGUMENTS

1. Run `tai start $ARGUMENTS`. If it fails, stop: show the errors and suggest `/tai:review-spec`. The hooks refuse edits under the source dirs until a start succeeds.
2. Read `.tai/context/$ARGUMENTS.md`. It is the ONLY source of business rules. Ignore business behaviour suggested by existing code, comments, tickets or your own expectations when it differs from the pack.
3. Implement exactly the decisions in the pack, context by context. Put a `// @rule R-...` comment (in the file's comment syntax) on the code that implements each rule. Make each rule's examples pass as tests in the project's usual test layout.
4. If a case is not covered by the pack (a missing context, value, edge case or error path), do not invent a rule. Stop coding that path, add the question to the feature's `open_questions` in `spec/features/`, and tell the human. The feature check then fails, so the work pauses until the human answers via `/tai:review-spec`.
5. Never edit approved rules, `approved_by`, `spec/tai.yaml`, `.tai/` or generated tests (`tests/spec` by default). The hooks deny these; do not work around them with shell commands.
6. If a hook says the spec changed since start, run `tai start $ARGUMENTS` again and re-read the pack before continuing.
7. When done, run `/tai:verify $ARGUMENTS`, then `tai stop`.
