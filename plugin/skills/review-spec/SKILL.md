---
name: review-spec
description: Walk the human through draft rules, conflicts, gaps and open questions one decision at a time, and record their approvals with `tai approve`. Use when the spec or a feature check has drafts, conflicts, gaps or open questions.
argument-hint: "[F-xxx]"
---

# Review the spec with the human

Scope: $ARGUMENTS (a feature id, or the whole spec if empty).

The human decides. You present, record and re-check. Never approve, resolve a conflict or answer an open question on your own judgment.

1. Run `tai check` (and `tai check --feature <F>` if a feature is given). Collect: draft rules the feature needs, conflicts, invariant overrides, gaps, open questions.
2. Present ONE item at a time, in this order: conflicts, gaps, open questions, drafts. For each: the rule text or question, its source, its examples, and what the code would do with each option. Then ask and wait.
3. Record the answer:
   - Approval: ask for the approver's name, then run `tai approve <RULE_ID> --by <their name>`. Claude Code will show a permission prompt: the human confirms it. If they decline, leave the rule as a draft.
   - A changed rule: edit the draft (statement, decision, examples) as dictated, keep `status: draft`, then ask for approval.
   - An answered question: remove it from `open_questions` and add or edit the draft rule that captures the answer, with `source: { type: interview, ref: "<name>, <date>" }`.
   - A rule the human rejects: set `status: deprecated` only if it is still a draft; approved rules are changed by the human directly.
4. Re-run the check after each decision and show what is left.
5. Finish with the remaining items, or "feature F-xxx is green: run /tai:implement F-xxx".
