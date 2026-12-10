//! Traceability: rule fingerprints, `@rule` tags, `tai trace record`,
//! `trailers`, `verify`, `tai impact` and stale features, driven through
//! the binary on copies of the refunds example.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const EXAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../examples/refunds");
const RULES: &str = "spec/rules/refunds.yaml";
const R3: &str = "Prorated contracts refund the unused share of the period.";

struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Project {
    /// The example's spec and source, with `tests:` running `commands`
    /// (runner: none) and its generated `.feature` written.
    fn new(commands: &[&str]) -> Project {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        copy_dir(&Path::new(EXAMPLE).join("spec"), &root.join("spec"));
        copy_dir(&Path::new(EXAMPLE).join("src"), &root.join("src"));
        let p = Project { _dir: dir, root };
        p.set_commands(commands);
        assert!(p.tai(&["gen-tests", "F-007"]).status.success());
        p
    }

    fn set_commands(&self, commands: &[&str]) {
        let mut cfg = String::from(
            "approvers:\n  default: { required: 1, people: [xavier] }\ntests:\n  runner: none\n  commands:\n",
        );
        for c in commands {
            cfg.push_str(&format!("    - {}\n", serde_json::to_string(c).unwrap()));
        }
        self.write("spec/tai.yaml", &cfg);
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path(rel)).unwrap()
    }

    fn write(&self, rel: &str, text: &str) {
        let p = self.path(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn tai(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tai"))
            .args(args)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args([
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&self.root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &self.root)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    fn verdicts(&self, verdict_of_r3: &str) -> String {
        let rules = [
            "R-REFUND-001",
            "R-REFUND-002",
            "R-REFUND-003",
            "R-REFUND-004",
            "R-REFUND-005",
        ];
        let v: Vec<Value> = rules
            .iter()
            .map(|r| {
                let verdict = if *r == "R-REFUND-003" {
                    verdict_of_r3
                } else {
                    "satisfied"
                };
                serde_json::json!({ "rule": r, "verdict": verdict, "evidence": "src/refund.ts:1" })
            })
            .collect();
        let path = "verdicts.json";
        self.write(path, &serde_json::to_string(&v).unwrap());
        path.to_string()
    }

    /// Traces of a feature on disk, oldest first.
    fn traces(&self, feature: &str) -> Vec<String> {
        let dir = self.path(&format!("trace/{feature}"));
        let mut names: Vec<String> = fs::read_dir(dir)
            .map(|rd| {
                rd.map(|e| e.unwrap().file_name().into_string().unwrap())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn edit_r3_statement(&self) {
        let text = self
            .read(RULES)
            .replace(R3, "Prorated contracts refund the unused days.");
        self.write(RULES, &text);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let dest = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &dest);
        } else {
            fs::copy(&p, &dest).unwrap();
        }
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn fingerprint_tracks_meaning_not_approvals() {
    let (spec, _) = tai::load::load(&Path::new(EXAMPLE).join("spec"));
    let rule = spec.rules["R-REFUND-003"].item.clone();
    let fp = tai::trace::fingerprint(&rule);
    assert_eq!(fp.len(), 16);

    let mut same = rule.clone();
    same.approved_by.push("finance-lead".into());
    same.status = tai::model::RuleStatus::Draft;
    same.source = None;
    same.statement = format!("  {}\n", same.statement.replace(' ', "   "));
    same.examples[0]
        .given
        .insert("paid".into(), serde_json::json!(120));
    assert_eq!(tai::trace::fingerprint(&same), fp);

    let mut changed = rule.clone();
    changed.statement.push_str(" Rounded down.");
    assert_ne!(tai::trace::fingerprint(&changed), fp);
    let mut changed = rule.clone();
    changed.examples[0]
        .then
        .insert("refund".into(), serde_json::json!(81));
    assert_ne!(tai::trace::fingerprint(&changed), fp);
    let mut changed = rule;
    changed.precedence = 1;
    assert_ne!(tai::trace::fingerprint(&changed), fp);
}

#[test]
fn record_writes_a_trace_and_trailers() {
    let p = Project::new(&["echo first", "true"]);
    let v = p.verdicts("satisfied");
    let out = p.tai(&["trace", "record", "F-007", "--verdicts", &v]);
    assert!(out.status.success(), "{out:?}");
    let traces = p.traces("F-007");
    assert_eq!(traces.len(), 1);
    let name = &traces[0];
    assert!(name.ends_with(".json") && name.len() == "20261210T110706Z-0123456789ab.json".len());
    let t: Value = serde_json::from_str(&p.read(&format!("trace/F-007/{name}"))).unwrap();
    assert_eq!(t["schema"], 1);
    assert_eq!(t["feature"], "F-007");
    assert_eq!(t["ok"], true);
    assert_eq!(t["parent_commit"], Value::Null, "not a git repository");
    assert_eq!(t["rules"].as_array().unwrap().len(), 5);
    let r3 = &t["rules"][2];
    assert_eq!(r3["id"], "R-REFUND-003");
    assert_eq!(r3["tags"], serde_json::json!(["src/refund.ts:53"]));
    assert_eq!(
        r3["scenarios"][0]["location"],
        "tests/spec/F-007.feature:70"
    );
    assert_eq!(t["tests"]["result"], "passed");
    assert_eq!(t["tests"]["commands"][0]["command"], "echo first");
    assert_eq!(t["tests"]["commands"][0]["exit_code"], 0);
    assert_eq!(t["verdicts"][2]["verdict"], "satisfied");

    let expected = format!(
        "Feature: F-007\nRules: R-REFUND-001, R-REFUND-002, R-REFUND-003, R-REFUND-004, R-REFUND-005\nTrace: trace/F-007/{name}\n"
    );
    assert!(stdout(&out).ends_with(&expected), "{}", stdout(&out));
    let out = p.tai(&["trace", "trailers", "F-007"]);
    assert!(out.status.success());
    assert_eq!(stdout(&out), expected);

    // Without verdicts, recorded as null.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(p.tai(&["trace", "record", "F-007"]).status.success());
    let traces = p.traces("F-007");
    assert_eq!(traces.len(), 2);
    let t: Value = serde_json::from_str(&p.read(&format!("trace/F-007/{}", traces[1]))).unwrap();
    assert_eq!(t["verdicts"], Value::Null);
    assert!(stdout(&p.tai(&["trace", "trailers", "F-007"])).contains(&traces[1]));

    // A trace is not part of the spec: recording does not change its hash.
    assert_eq!(t["spec_hash"], {
        let (spec, _) = tai::load::load(&p.path("spec"));
        Value::String(spec.hash)
    });
}

#[test]
fn record_defaults_to_the_active_feature() {
    let p = Project::new(&["true"]);
    let out = p.tai(&["trace", "record"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(p.tai(&["start", "F-007"]).status.success());
    assert!(p.tai(&["trace", "record"]).status.success());
    assert_eq!(p.traces("F-007").len(), 1);
    assert!(stdout(&p.tai(&["trace", "trailers"])).starts_with("Feature: F-007\n"));
}

#[test]
fn record_refuses_failures_unless_allowed() {
    let p = Project::new(&["true", "exit 3", "echo never"]);
    let out = p.tai(&["trace", "record", "F-007"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("`exit 3` failed (exit code 3)"),
        "{out:?}"
    );
    assert!(p.traces("F-007").is_empty());

    let out = p.tai(&["trace", "record", "F-007", "--allow-failing"]);
    assert!(out.status.success(), "{out:?}");
    let t: Value =
        serde_json::from_str(&p.read(&format!("trace/F-007/{}", p.traces("F-007")[0]))).unwrap();
    assert_eq!(t["ok"], false);
    assert_eq!(t["tests"]["result"], "failed");
    let results: Vec<&str> = t["tests"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["result"].as_str().unwrap())
        .collect();
    assert_eq!(results, ["passed", "failed", "not_run"]);
    // Verify warns about it, but it is not drift.
    let out = p.tai(&["trace", "verify"]);
    assert!(out.status.success(), "{out:?}");
    assert!(stderr(&out).contains("W-TRACE-FAILING"), "{out:?}");

    // Verdicts other than satisfied fail too.
    p.set_commands(&["true"]);
    let v = p.verdicts("not evidenced");
    let out = p.tai(&["trace", "record", "F-007", "--verdicts", &v]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("R-REFUND-003: not evidenced"),
        "{out:?}"
    );

    // Stale generated tests fail before any command runs.
    p.write("tests/spec/F-007.feature", "Feature: hand-edited\n");
    let out = p.tai(&["trace", "record", "F-007"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("out of date"), "{out:?}");
}

#[test]
fn record_validates_verdicts() {
    let p = Project::new(&["true"]);
    p.write("v.json", r#"[{"rule": "R-NOPE", "verdict": "satisfied"}]"#);
    let out = p.tai(&["trace", "record", "F-007", "--verdicts", "v.json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("does not govern F-007"), "{out:?}");
    p.write("v.json", r#"[{"rule": "R-REFUND-001", "verdict": "fine"}]"#);
    let out = p.tai(&["trace", "record", "F-007", "--verdicts", "v.json"]);
    assert_eq!(out.status.code(), Some(2));
    // A missing verdict is a failure.
    p.write(
        "v.json",
        r#"[{"rule": "R-REFUND-001", "verdict": "satisfied", "evidence": "x"}]"#,
    );
    let out = p.tai(&["trace", "record", "F-007", "--verdicts", "v.json"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("R-REFUND-002: no verdict"), "{out:?}");
    // The feature gate comes first.
    let f = "spec/features/F-007-refund-api.yaml";
    let text = p
        .read(f)
        .replace("open_questions: []", "open_questions: [\"?\"]");
    p.write(f, &text);
    let out = p.tai(&["trace", "record", "F-007"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("E-OPEN-QUESTION"), "{out:?}");
}

#[test]
fn a_rule_edit_makes_the_feature_stale_until_recorded_again() {
    let p = Project::new(&["true"]);
    assert!(p.tai(&["trace", "record", "F-007"]).status.success());
    assert!(p.tai(&["check", "--strict"]).status.success());
    assert!(p.tai(&["trace", "verify"]).status.success());

    // Approving or re-sourcing a rule changes nothing.
    let text = p.read(RULES).replace(
        "ref: \"terms-of-sale.md#prorated\"",
        "ref: \"terms-of-sale.md#prorata\"",
    );
    p.write(RULES, &text);
    assert!(p.tai(&["check", "--strict"]).status.success());

    p.edit_r3_statement();
    let out = p.tai(&["impact", "R-REFUND-003", "--format", "json"]);
    assert!(out.status.success());
    let i: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(i["features"][0]["id"], "F-007");
    assert_eq!(i["features"][0]["status"], "stale");
    assert_eq!(i["traces"][0]["state"], "stale");
    assert_eq!(i["tags"], serde_json::json!(["src/refund.ts:53"]));
    assert_eq!(i["scenarios"][0]["location"], "tests/spec/F-007.feature:70");
    let text = stdout(&p.tai(&["impact", "R-REFUND-003"]));
    assert!(text.contains("F-007 (cites, governed): stale"), "{text}");
    // Other rules' traces are still current.
    let i: Value = serde_json::from_slice(
        &p.tai(&["impact", "R-REFUND-002", "--format", "json"])
            .stdout,
    )
    .unwrap();
    assert_eq!(i["traces"][0]["state"], "current");
    assert_eq!(i["features"][0]["status"], "stale");

    let out = p.tai(&["check"]);
    assert!(out.status.success(), "a warning only: {out:?}");
    let err = stderr(&out);
    assert!(
        err.contains("W-STALE") && err.contains("R-REFUND-003 changed"),
        "{err}"
    );
    let out = p.tai(&["check", "--feature", "F-007"]);
    assert!(out.status.success(), "the feature gate stays open: {out:?}");
    assert!(stderr(&out).contains("W-STALE"));
    assert_eq!(p.tai(&["check", "--strict"]).status.code(), Some(1));
    let out = p.tai(&["trace", "verify"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("E-STALE"), "{out:?}");
    let out = p.tai(&["trace", "trailers", "F-007"]);
    assert_eq!(out.status.code(), Some(1), "no trailers for a stale trace");

    // Regenerate (the scenario names carry the statement) and re-record.
    assert!(p.tai(&["gen-tests", "F-007"]).status.success());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(p.tai(&["trace", "record", "F-007"]).status.success());
    assert!(p.tai(&["check", "--strict"]).status.success());
    assert!(p.tai(&["trace", "verify"]).status.success());
    let i: Value = serde_json::from_slice(
        &p.tai(&["impact", "R-REFUND-003", "--format", "json"])
            .stdout,
    )
    .unwrap();
    let states: Vec<(&str, bool)> = i["traces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["state"].as_str().unwrap(), t["latest"].as_bool().unwrap()))
        .collect();
    assert_eq!(states, [("stale", false), ("current", true)]);
    assert_eq!(i["features"][0]["status"], "current");
}

#[test]
fn a_removed_rule_makes_the_feature_stale() {
    let p = Project::new(&["true"]);
    assert!(p.tai(&["trace", "record", "F-007"]).status.success());
    // R-REFUND-004 removed: the used_up context then falls back to
    // R-REFUND-003 (its parent's rule), so the governing set shrinks.
    let text = p.read(RULES);
    let start = text.find("  # Added for the gap").unwrap();
    let end = text.find("  - id: R-REFUND-005").unwrap();
    p.write(RULES, &format!("{}{}", &text[..start], &text[end..]));
    let out = p.tai(&["trace", "verify"]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(
        err.contains("R-REFUND-004 was removed from the spec"),
        "{err}"
    );
    let i: Value = serde_json::from_slice(
        &p.tai(&["impact", "R-REFUND-004", "--format", "json"])
            .stdout,
    )
    .unwrap();
    assert_eq!(i["in_spec"], false);
    assert_eq!(i["traces"][0]["state"], "removed");
}

#[test]
fn unknown_tags_warn_in_check_and_fail_verify() {
    let p = Project::new(&["true"]);
    p.write(
        "src/extra.py",
        "# @rule R-REFUND-404: not a rule\n# @rule R-REFUND-002, also a rule\n",
    );
    // Skipped dirs are not scanned.
    p.write("src/node_modules/x/index.js", "// @rule R-NOPE\n");
    let out = p.tai(&["check"]);
    assert!(out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("W-UNKNOWN-TAG")
            && err.contains("src/extra.py:1")
            && err.contains("R-REFUND-404`"),
        "{err}"
    );
    assert!(!err.contains("R-NOPE"), "{err}");
    let out = p.tai(&["trace", "verify"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("E-UNKNOWN-TAG"));
    let i: Value = serde_json::from_slice(
        &p.tai(&["impact", "R-REFUND-002", "--format", "json"])
            .stdout,
    )
    .unwrap();
    assert_eq!(
        i["tags"],
        serde_json::json!(["src/extra.py:2", "src/refund.ts:50"])
    );
}

#[test]
fn unreadable_traces_fail_verify() {
    let p = Project::new(&["true"]);
    p.write("trace/F-007/broken.json", "{ not json");
    let out = p.tai(&["trace", "verify"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("E-TRACE"), "{out:?}");
    let out = p.tai(&["check"]);
    assert!(out.status.success());
    assert!(stderr(&out).contains("W-STALE"));
}

#[test]
fn verify_since_requires_a_trace_for_changed_tagged_files() {
    let p = Project::new(&["true"]);
    // Outside git: the --since part is skipped with a note.
    let out = p.tai(&["trace", "verify", "--since", "main"]);
    assert!(out.status.success(), "{out:?}");
    assert!(stderr(&out).contains("skipped"), "{out:?}");

    p.git(&["init", "-q"]);
    p.git(&["add", "-A"]);
    p.git(&["commit", "-q", "-m", "base"]);
    p.git(&["checkout", "-q", "-b", "work"]);
    assert!(p
        .tai(&["trace", "verify", "--since", "main"])
        .status
        .success());
    let out = p.tai(&["trace", "verify", "--since", "no-such-ref"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");

    // A tagged file changes (uncommitted, then committed): no trace yet.
    let text = p
        .read("src/refund.ts")
        .replace("return req.paid;", "return req.paid * 1;");
    p.write("src/refund.ts", &text);
    let out = p.tai(&["trace", "verify", "--since", "main"]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(
        err.contains("E-UNTRACED")
            && err.contains("src/refund.ts")
            && err.contains("tai trace record F-007"),
        "{err}"
    );
    p.git(&["commit", "-qam", "change"]);
    assert_eq!(
        p.tai(&["trace", "verify", "--since", "main"]).status.code(),
        Some(1)
    );
    // An untracked file without tags is fine.
    p.write("src/notes.ts", "export const x = 1;\n");
    // A trace recorded after the base covers it, committed or not.
    assert!(p.tai(&["trace", "record", "F-007"]).status.success());
    let out = p.tai(&["trace", "verify", "--since", "main"]);
    assert!(out.status.success(), "{out:?}");
    p.git(&["add", "-A"]);
    p.git(&["commit", "-qm", "trace"]);
    assert!(p
        .tai(&["trace", "verify", "--since", "main"])
        .status
        .success());

    // A trace that already existed at the base does not cover a new change.
    p.git(&["checkout", "-q", "-b", "next"]);
    let text = p
        .read("src/refund.ts")
        .replace("return req.paid * 1;", "return req.paid;");
    p.write("src/refund.ts", &text);
    assert_eq!(
        p.tai(&["trace", "verify", "--since", "work"]).status.code(),
        Some(1)
    );
    let t: Value =
        serde_json::from_str(&p.read(&format!("trace/F-007/{}", p.traces("F-007")[0]))).unwrap();
    assert_eq!(t["parent_commit"].as_str().map(str::len), Some(40));
}
