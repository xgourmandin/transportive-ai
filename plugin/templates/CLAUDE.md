<!-- Add this section to your repository's CLAUDE.md. Requires the tai plugin and CLI. -->

## Business rules (tai)

Business rules live in `spec/` and are approved by humans. The AI never decides what "correct" means.

1. Never invent a business rule. If a case is not covered by the spec or the context pack, add an `open_questions` entry to the feature and ask the human.
2. Write business code only for a feature that passes `tai check --feature F-xxx`, through `/tai:implement F-xxx`, using `.tai/context/F-xxx.md` as the only source of business rules.
3. Tag the code that implements a rule with a `@rule R-...` comment.
4. Never edit approved rules or `approved_by`, `spec/tai.yaml`, `.tai/`, or generated tests (`tests/spec/`, regenerated only by `tai gen-tests`). Approvals are made by a human with `tai approve <RULE_ID> --by <name>`.
5. Tests are generated from the spec, never written by the implementing agent. Its only test code is the adapter `tests/tai-adapter.ts`, which maps the generated steps onto the real code, without logic or expected values of its own. `tai test F-xxx` must pass.

Workflow, in order:

1. `/tai:extract` - mine rules from code, docs, tickets or interviews into `draft` rules.
2. `/tai:feature` - turn a request into `spec/features/F-xxx.yaml` and see its coverage gaps.
3. `/tai:review-spec` - the human resolves conflicts, gaps and open questions and approves rules.
4. `/tai:implement F-xxx` - code from the context pack once the feature is green.
5. `/tai:verify F-xxx` - feature check, `tai test`, and an independent per-rule and adapter review.

Hooks enforce rules 2 and 4 (best effort for shell commands), and the Stop hook runs `tai test` for the active feature; CI runs `tai check` and `tai gen-tests --check` as the backstop.
