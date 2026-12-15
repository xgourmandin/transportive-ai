<!-- Add this section to your repository's CLAUDE.md. Requires the tai plugin and CLI. -->

## Business rules (tai)

Business rules live in `spec/` and are approved by humans. The AI never decides what "correct" means.

1. Never invent a business rule. If a case is not covered by the spec or the context pack, add an `open_questions` entry to the feature and ask the human.
2. Write business code only for a feature that passes `tai check --feature F-xxx`, through `/tai:implement F-xxx`, using `.tai/context/F-xxx.md` as the only source of business rules.
3. Tag the code that implements a rule with a `@rule R-...` comment.
4. Never edit approved rules or `approved_by`, `spec/tai.yaml`, `.tai/`, trace records (`trace/`, written only by `tai trace record`), or generated tests (`tests/spec/`, regenerated only by `tai gen-tests`). Approvals are made by a human with `tai approve <RULE_ID> --by <name>`.
5. Tests are generated from the spec, never written by the implementing agent. Its only test code is the adapter (`tests/tai-adapter.ts`, `tests/tai_adapter.py` for Python, or `tests/TaiAdapter.kt` for Kotlin), which maps the generated steps onto the real code, without logic or expected values of its own. `tai test F-xxx` must pass.
6. Every commit that implements a feature includes the trace recorded by `/tai:verify` and ends with the trailers from `tai trace trailers F-xxx`:

   ```
   Feature: F-xxx
   Rules: R-..., R-...
   Trace: trace/F-xxx/<stamp>-<hash>.json
   ```

   When a rule changes, `tai impact R-...` lists the features, code, tests and traces to look at again; the affected features are stale until re-verified.

Workflow, in order:

1. `/tai:extract` - mine rules from code, docs, tickets or interviews into `draft` rules.
2. `/tai:feature` - turn a request into `spec/features/F-xxx.yaml` and see its coverage gaps.
3. `/tai:review-spec` - the human resolves conflicts, gaps and open questions and approves rules.
4. `/tai:implement F-xxx` - code from the context pack once the feature is green.
5. `/tai:verify F-xxx` - feature check, `tai test`, an independent per-rule and adapter review, then the trace record and the commit trailers.

Hooks enforce rules 2 and 4 (best effort for shell commands), and the Stop hook runs `tai test` for the active feature; CI runs `tai check`, `tai gen-tests --check` and `tai trace verify` as the backstop.
