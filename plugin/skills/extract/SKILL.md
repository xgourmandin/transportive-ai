---
name: extract
description: Mine business rules from code, docs, tickets or an interview transcript into draft rules in spec/rules/. Use when asked to capture, extract or document business rules, or before writing a feature for a domain with no spec yet.
argument-hint: "[source: path, ticket, or transcript]"
---

# Extract business rules into drafts

Source to mine: $ARGUMENTS

You record what the source says. You never decide what is correct.

1. Read the source and `spec/` (contexts, existing rules) so you reuse ids, contexts and decision point names.
2. For each business rule you find, add a rule to the matching `spec/rules/<domain>.yaml`:
   - `id`: next free `R-<DOMAIN>-NNN`; `statement`: one sentence, in business words.
   - `kind`: `invariant` (holds everywhere) or `contextual` with `applies_in`.
   - `decision`: the decision point(s) it sets, named like the existing ones.
   - `examples`: at least one concrete `given` / `when` / `then`, taken from the source.
   - `source`: `{ type: code|doc|ticket|interview, ref: "<file:line, URL, or who/when>" }`.
   - `status: draft`. Never write `status: approved` or `approved_by`: only a human approves, with `tai approve` (the hooks refuse it anyway).
3. Anything ambiguous, contradictory or only implied: do not guess. Add it to the relevant feature's `open_questions` (or list it in your answer if no feature exists yet), quoting the source.
4. Add contexts to `spec/contexts/` only when the source names a situation that changes behaviour.
5. Run `tai check`. Fix schema, reference and example errors you caused. Leave conflicts between drafts in place and report them: resolving them is a human decision.
6. Report: rules added (id, statement, source), open questions, and `tai check` output. Suggest `/tai:review-spec` for approval.
