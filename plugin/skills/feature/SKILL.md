---
name: feature
description: Turn a change request into a tai feature file (spec/features/F-xxx.yaml), run the feature gate, and list the gaps as questions for the human. Use before any business-code change that has no feature yet.
argument-hint: "[change request]"
---

# Write a feature and gate it

Request: $ARGUMENTS

1. Read `spec/` and pick the next free feature id `F-NNN`.
2. Write `spec/features/F-NNN-<slug>.yaml`:
   ```yaml
   feature:
     id: F-NNN
     intent: <one sentence: what the change does, for whom>
     contexts: [<every context where behaviour may differ>]
     decision_points: [<every business decision the code will make>]
     rules: [<ids of the rules that govern them>]
     open_questions: [<anything the request leaves undecided>]
   ```
   List decision points from the business side (amount, eligibility, limits, duplicates...), not from the code you imagine. When unsure whether a context matters, include it: a gap is cheaper than a silent assumption.
3. Run `tai check --feature F-NNN` and show the coverage matrix as printed.
4. Turn every error into a question for the human, one line each:
   - `E-GAP`: "In <context>, what should <decision point> be?"
   - `E-CONFLICT` / `E-INVARIANT-OVERRIDE`: "Rules X and Y disagree on ...: which wins?"
   - `E-UNAPPROVED`: "Rule X is a draft: approve it?"
   - `E-OPEN-QUESTION`: the question itself.
5. Do not fill gaps yourself. You may draft a candidate rule (`status: draft`, with `source` pointing at the request) when the human has stated the answer; otherwise ask. Next step: `/tai:review-spec`.
