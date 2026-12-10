use std::fs;
use std::path::{Path, PathBuf};
use tai::check::{check_feature, check_spec};
use tai::diag::{Code, Diagnostic, Severity};
use tai::load::load;

const CONTEXTS: &str = r#"
contexts:
  - id: contract
  - id: contract.standard
    extends: [contract]
  - id: contract.prorated
    extends: [contract]
"#;

const RULES: &str = r#"
domain: refunds
rules:
  - id: R-1
    statement: Refund at most once.
    kind: invariant
    decision: { duplicate_execution: forbidden }
    examples: [{ then: { rejected: true } }]
    status: approved
    approved_by: [xavier]
  - id: R-2
    statement: Standard refunds in full.
    kind: contextual
    applies_in: [contract.standard]
    decision: { refund_amount: full }
    examples: [{ given: { paid: 10 }, then: { refund: 10 } }]
    status: approved
    approved_by: [xavier]
  - id: R-3
    statement: Prorated refunds pro rata.
    kind: contextual
    applies_in: [contract.prorated]
    decision: { refund_amount: prorated }
    examples: [{ given: { paid: 30, days_used: 10, period_days: 30 }, then: { refund: 20 } }]
    status: approved
    approved_by: [xavier]
"#;

const FEATURE: &str = r#"
feature:
  id: F-1
  intent: Refund API
  contexts: [contract.standard, contract.prorated]
  decision_points: [refund_amount, duplicate_execution]
  rules: [R-1, R-2, R-3]
"#;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

/// Builds a spec dir from (relative path, contents) pairs.
fn spec(files: &[(&str, &str)]) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("spec");
    for (rel, text) in files {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    Fixture { _dir: dir, root }
}

fn base() -> Vec<(&'static str, String)> {
    vec![
        ("contexts/c.yaml", CONTEXTS.to_string()),
        ("rules/r.yaml", RULES.to_string()),
        ("features/f.yaml", FEATURE.to_string()),
    ]
}

fn build(files: Vec<(&'static str, String)>) -> Fixture {
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (*a, b.as_str())).collect();
    spec(&refs)
}

fn run_spec(root: &Path) -> Vec<Diagnostic> {
    let (s, mut d) = load(root);
    d.extend(check_spec(&s));
    d
}

fn run_feature(root: &Path, f: &str) -> Vec<Diagnostic> {
    let (s, mut d) = load(root);
    d.extend(check_feature(&s, f).0);
    d
}

fn errors(d: &[Diagnostic]) -> Vec<Code> {
    d.iter()
        .filter(|x| x.severity == Severity::Error)
        .map(|x| x.code)
        .collect()
}

fn with(files: &mut Vec<(&'static str, String)>, path: &str, f: impl Fn(&str) -> String) {
    let e = files.iter_mut().find(|(p, _)| *p == path).unwrap();
    e.1 = f(&e.1);
}

#[test]
fn clean_spec_passes() {
    let fx = build(base());
    assert_eq!(errors(&run_spec(&fx.root)), vec![]);
    assert_eq!(errors(&run_feature(&fx.root, "F-1")), vec![]);
}

#[test]
fn example_spec_passes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/refunds/spec");
    let d = run_feature(&root, "F-007");
    assert!(d.is_empty(), "{d:#?}");
}

#[test]
fn schema_error_on_unknown_field() {
    let mut f = base();
    with(&mut f, "rules/r.yaml", |s| {
        s.replace("statement: Standard", "statment: Standard")
    });
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::Schema));
}

#[test]
fn duplicate_id() {
    let mut f = base();
    f.push(("contexts/d.yaml", "contexts:\n  - id: contract\n".into()));
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::DuplicateId));
}

#[test]
fn dangling_and_cycle() {
    let mut f = base();
    f.push((
        "contexts/d.yaml",
        "contexts:\n  - id: a\n    extends: [b]\n  - id: b\n    extends: [a]\n  - id: c\n    extends: [nope]\n"
            .into(),
    ));
    let fx = build(f);
    let e = errors(&run_spec(&fx.root));
    assert!(e.contains(&Code::Cycle));
    assert!(e.contains(&Code::Dangling));
}

#[test]
fn missing_example() {
    let mut f = base();
    with(&mut f, "rules/r.yaml", |s| {
        s.replace(
            "    examples: [{ given: { paid: 10 }, then: { refund: 10 } }]\n",
            "",
        )
    });
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::NoExample));
}

#[test]
fn conflict_between_equal_rules() {
    let mut f = base();
    with(&mut f, "rules/r.yaml", |s| {
        s.to_string()
            + r#"
  - id: R-4
    statement: Standard refunds nothing.
    kind: contextual
    applies_in: [contract.standard]
    decision: { refund_amount: none }
    examples: [{ then: { refund: 0 } }]
    status: approved
    approved_by: [xavier]
"#
    });
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::Conflict));
    assert!(errors(&run_feature(&fx.root, "F-1")).contains(&Code::Conflict));
}

#[test]
fn precedence_resolves_conflict() {
    let mut f = base();
    with(&mut f, "rules/r.yaml", |s| {
        s.to_string()
            + r#"
  - id: R-4
    statement: Promo overrides standard refunds.
    kind: contextual
    applies_in: [contract.standard]
    decision: { refund_amount: none }
    precedence: 10
    examples: [{ then: { refund: 0 } }]
    status: approved
    approved_by: [xavier]
"#
    });
    with(&mut f, "features/f.yaml", |s| {
        s.replace("[R-1, R-2, R-3]", "[R-1, R-2, R-3, R-4]")
    });
    let fx = build(f);
    assert_eq!(errors(&run_spec(&fx.root)), vec![]);
}

#[test]
fn more_specific_context_wins() {
    let mut f = base();
    with(&mut f, "rules/r.yaml", |s| {
        s.to_string()
            + r#"
  - id: R-0
    statement: By default, refund in full.
    kind: contextual
    applies_in: [contract]
    decision: { refund_amount: full }
    examples: [{ then: { refund: 1 } }]
    status: approved
    approved_by: [xavier]
"#
    });
    let fx = build(f);
    // R-3 (prorated) beats R-0 (parent) without a conflict.
    assert_eq!(errors(&run_spec(&fx.root)), vec![]);
}

#[test]
fn invariant_override() {
    let mut f = base();
    with(&mut f, "rules/r.yaml", |s| {
        s.replace(
            "decision: { refund_amount: full }",
            "decision: { refund_amount: full, duplicate_execution: allowed }",
        )
    });
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::InvariantOverride));
}

#[test]
fn gap_in_feature() {
    let mut f = base();
    with(&mut f, "features/f.yaml", |s| {
        s.replace(
            "[refund_amount, duplicate_execution]",
            "[refund_amount, duplicate_execution, refund_channel]",
        )
    });
    let fx = build(f);
    let e = errors(&run_feature(&fx.root, "F-1"));
    assert_eq!(e.iter().filter(|c| **c == Code::Gap).count(), 2, "{e:?}");
}

#[test]
fn draft_rule_blocks_feature() {
    let mut f = base();
    with(&mut f, "rules/r.yaml", |s| {
        s.replacen(
            "    status: approved\n    approved_by: [xavier]\n  - id: R-3",
            "    status: draft\n  - id: R-3",
            1,
        )
    });
    let fx = build(f);
    assert_eq!(errors(&run_spec(&fx.root)), vec![]);
    assert!(errors(&run_feature(&fx.root, "F-1")).contains(&Code::Unapproved));
}

#[test]
fn uncited_governing_rule() {
    let mut f = base();
    with(&mut f, "features/f.yaml", |s| {
        s.replace("[R-1, R-2, R-3]", "[R-1, R-2]")
    });
    let fx = build(f);
    assert!(errors(&run_feature(&fx.root, "F-1")).contains(&Code::Uncited));
}

#[test]
fn open_question_blocks_feature() {
    let mut f = base();
    with(&mut f, "features/f.yaml", |s| {
        s.to_string() + "  open_questions: [\"What about partial shipments?\"]\n"
    });
    let fx = build(f);
    assert!(errors(&run_feature(&fx.root, "F-1")).contains(&Code::OpenQuestion));
}

#[test]
fn approvals_follow_domain_policy() {
    let mut f = base();
    f.push((
        "tai.yaml",
        "approvers:\n  default: { required: 1 }\n  domains:\n    refunds: { required: 2, people: [xavier, finance] }\n"
            .into(),
    ));
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::Approval));

    let mut f = base();
    f.push((
        "tai.yaml",
        "approvers:\n  default: { required: 1, people: [someone-else] }\n".into(),
    ));
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::Approval));
}

#[test]
fn transitions() {
    let ok = "transitions:\n  - id: T\n    from: contract.standard\n    to: contract.prorated\n    carries: [duplicate_execution]\n    changes: [refund_amount]\n";
    let mut f = base();
    f.push(("transitions/t.yaml", ok.into()));
    let fx = build(f);
    assert_eq!(errors(&run_spec(&fx.root)), vec![]);

    // Unspecified decision point.
    let mut f = base();
    f.push((
        "transitions/t.yaml",
        ok.replace("    changes: [refund_amount]\n", ""),
    ));
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::Transition));

    // Carrying a value that differs.
    let mut f = base();
    f.push((
        "transitions/t.yaml",
        ok.replace(
            "carries: [duplicate_execution]",
            "carries: [duplicate_execution, refund_amount]",
        )
        .replace("    changes: [refund_amount]\n", ""),
    ));
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::Transition));

    // Changing an invariant.
    let mut f = base();
    f.push((
        "transitions/t.yaml",
        ok.replace("carries: [duplicate_execution]", "carries: []")
            .replace(
                "changes: [refund_amount]",
                "changes: [refund_amount, duplicate_execution]",
            ),
    ));
    let fx = build(f);
    assert!(errors(&run_spec(&fx.root)).contains(&Code::Transition));
}

#[test]
fn spec_hash_changes_with_content() {
    let a = build(base());
    let mut f = base();
    with(&mut f, "rules/r.yaml", |s| {
        s.replace("Refund at most once.", "Refund once.")
    });
    let b = build(f);
    assert_ne!(load(&a.root).0.hash, load(&b.root).0.hash);
}
