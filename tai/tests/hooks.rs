//! End-to-end tests of `tai start/stop/status/approve` and the Claude Code
//! hook handlers, driven through the binary with hook JSON on stdin.

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const DRAFT: &str = r#"
  # A draft added by an agent.
  - id: R-REFUND-099
    statement: Refunds are paid to the original payment method.
    kind: invariant
    decision: { refund_channel: original_method }
    examples:
      - then: { channel: original_method }
    status: draft
"#;

struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Project {
    /// A copy of examples/refunds with an empty `src/`.
    fn new() -> Project {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/refunds/spec");
        copy_dir(&example, &root.join("spec"));
        // Without the example's `tests:` (npm commands); tests opt in.
        fs::write(
            root.join("spec/tai.yaml"),
            "approvers:\n  default: { required: 1, people: [xavier] }\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        Project { _dir: dir, root }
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

    fn tai(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tai"))
            .args(args)
            .current_dir(&self.root)
            .env_remove("CLAUDE_PROJECT_DIR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// Runs `tai hook pre-tool-use`; returns (decision, reason). An empty
    /// stdout is ("none", "").
    fn pre(&self, tool: &str, input: Value) -> (String, String) {
        let ev = json!({
            "hook_event_name": "PreToolUse",
            "cwd": self.root,
            "tool_name": tool,
            "tool_input": input,
        });
        let out = self.tai(&["hook", "pre-tool-use"], &ev.to_string());
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        if text.trim().is_empty() {
            return ("none".into(), String::new());
        }
        let v: Value = serde_json::from_str(&text).unwrap();
        let h = &v["hookSpecificOutput"];
        assert_eq!(h["hookEventName"], "PreToolUse");
        match h["permissionDecision"].as_str() {
            Some(d) => (
                d.to_string(),
                h["permissionDecisionReason"].as_str().unwrap().to_string(),
            ),
            None => (
                "note".into(),
                h["additionalContext"].as_str().unwrap().to_string(),
            ),
        }
    }

    fn write_tool(&self, rel: &str, content: &str) -> (String, String) {
        self.pre(
            "Write",
            json!({ "file_path": self.path(rel), "content": content }),
        )
    }

    fn edit_tool(&self, rel: &str, old: &str, new: &str) -> (String, String) {
        self.pre(
            "Edit",
            json!({ "file_path": self.path(rel), "old_string": old, "new_string": new }),
        )
    }

    fn bash(&self, cmd: &str) -> (String, String) {
        self.pre("Bash", json!({ "command": cmd }))
    }

    /// Runs `tai hook stop`; returns the block reason, if any.
    fn stop_hook(&self, active: bool) -> Option<String> {
        let ev = json!({ "hook_event_name": "Stop", "cwd": self.root, "stop_hook_active": active });
        let out = self.tai(&["hook", "stop"], &ev.to_string());
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        if text.trim().is_empty() {
            return None;
        }
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["decision"], "block");
        Some(v["reason"].as_str().unwrap().to_string())
    }

    fn start(&self, f: &str) -> Output {
        self.tai(&["start", f], "")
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

const RULES: &str = "spec/rules/refunds.yaml";

// --- no spec, other tools, other files ---

#[test]
fn no_spec_dir_allows_everything() {
    let p = Project::new();
    fs::remove_dir_all(p.path("spec")).unwrap();
    assert_eq!(p.write_tool("src/a.rs", "x").0, "none");
    assert_eq!(p.write_tool(".tai/active.json", "{}").0, "none");
    assert_eq!(p.stop_hook(false), None);
}

#[test]
fn unrelated_files_and_tools_are_allowed() {
    let p = Project::new();
    assert_eq!(p.write_tool("README.md", "x").0, "none");
    assert_eq!(
        p.pre(
            "Write",
            json!({ "file_path": "/elsewhere/src/a.rs", "content": "x" })
        )
        .0,
        "none"
    );
    assert_eq!(
        p.pre("Read", json!({ "file_path": p.path("src/a.rs") })).0,
        "none"
    );
    assert_eq!(p.bash("cargo test && git status").0, "none");
}

// --- .tai/ and generated dirs ---

#[test]
fn tai_dir_is_read_only() {
    let p = Project::new();
    let (d, r) = p.write_tool(".tai/active.json", "{}");
    assert_eq!(d, "deny");
    assert!(r.contains(".tai/"), "{r}");
    assert_eq!(p.edit_tool(".tai/context/F-007.md", "a", "b").0, "deny");
}

#[test]
fn generated_dirs_are_read_only() {
    let p = Project::new();
    assert_eq!(p.write_tool("tests/spec/refunds.feature", "x").0, "deny");
    // Configured paths replace the defaults.
    p.write(
        "spec/tai.yaml",
        "approvers:\n  default: { required: 1, people: [xavier] }\npaths:\n  source: [app]\n  generated: [gen]\n",
    );
    assert_eq!(p.write_tool("gen/x.rs", "x").0, "deny");
    assert_eq!(p.write_tool("tests/spec/x.rs", "x").0, "none");
    assert_eq!(p.write_tool("app/x.rs", "x").0, "deny");
    assert_eq!(p.write_tool("src/x.rs", "x").0, "none");
}

#[test]
fn trace_dir_is_written_only_by_tai() {
    let p = Project::new();
    let (d, r) = p.write_tool("trace/F-007/x.json", "{}");
    assert_eq!(d, "deny");
    assert!(r.contains("tai trace record"), "{r}");
    assert_eq!(p.edit_tool("trace/F-007/x.json", "a", "b").0, "deny");
    for cmd in [
        "rm -rf trace",
        "echo '{}' > trace/F-007/x.json",
        "sed -i 's/false/true/' trace/F-007/x.json",
        "mv /tmp/x.json trace/F-007/",
    ] {
        assert_eq!(p.bash(cmd).0, "deny", "{cmd}");
    }
    for cmd in [
        "tai trace record F-007 --verdicts /tmp/v.json",
        "tai trace trailers F-007",
        "cat trace/F-007/x.json",
        "git add trace",
    ] {
        assert_eq!(p.bash(cmd).0, "none", "{cmd}");
    }
    // `paths.trace` moves it.
    p.write(
        "spec/tai.yaml",
        "approvers:\n  default: { required: 1, people: [xavier] }\npaths:\n  trace: docs/trace\n",
    );
    assert_eq!(p.write_tool("docs/trace/F-007/x.json", "{}").0, "deny");
    assert_eq!(p.write_tool("trace/x.json", "{}").0, "none");
}

#[test]
fn spec_config_edit_asks_the_human() {
    let p = Project::new();
    assert_eq!(
        p.edit_tool(
            "spec/tai.yaml",
            "people: [xavier]",
            "people: [xavier, claude]"
        )
        .0,
        "ask"
    );
}

// --- source gate, start, stop, status ---

#[test]
fn source_edit_needs_an_active_green_feature() {
    let p = Project::new();
    let (d, r) = p.write_tool("src/refund.rs", "fn x() {}");
    assert_eq!(d, "deny");
    assert!(r.contains("tai start"), "{r}");

    let out = p.start("F-007");
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let active: Value = serde_json::from_str(&p.read(".tai/active.json")).unwrap();
    assert_eq!(active["feature"], "F-007");
    assert_eq!(active["spec_hash"].as_str().unwrap().len(), 64);
    assert!(active["started_at"].as_str().unwrap().ends_with('Z'));
    assert!(p.read(".tai/context/F-007.md").contains("R-REFUND-003"));

    assert_eq!(p.write_tool("src/refund.rs", "fn x() {}").0, "none");
    // Relative paths are resolved against the hook's cwd.
    assert_eq!(
        p.pre(
            "Edit",
            json!({ "file_path": "src/../src/refund.rs", "old_string": "x", "new_string": "y" })
        )
        .0,
        "none"
    );

    let status = String::from_utf8(p.tai(&["status"], "").stdout).unwrap();
    assert!(status.contains("active feature: F-007"), "{status}");
    assert!(status.contains("unchanged since start"), "{status}");

    let out = p.tai(&["stop"], "");
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .contains("stopped F-007"));
    assert!(!p.path(".tai/active.json").exists());
    assert_eq!(p.write_tool("src/refund.rs", "fn x() {}").0, "deny");
}

#[test]
fn source_edit_denied_when_spec_changed_since_start() {
    let p = Project::new();
    assert!(p.start("F-007").status.success());
    // An unrelated draft keeps the feature green but changes the hash.
    let text = p.read(RULES) + DRAFT;
    p.write(RULES, &text);
    let (d, r) = p.write_tool("src/refund.rs", "x");
    assert_eq!(d, "deny");
    assert!(
        r.contains("spec changed") && r.contains("tai start F-007"),
        "{r}"
    );
    let status = String::from_utf8(p.tai(&["status"], "").stdout).unwrap();
    assert!(status.contains("changed since start"), "{status}");
    // Restarting picks up the new spec.
    assert!(p.start("F-007").status.success());
    assert_eq!(p.write_tool("src/refund.rs", "x").0, "none");
}

#[test]
fn source_edit_denied_when_feature_check_fails() {
    let p = Project::new();
    assert!(p.start("F-007").status.success());
    let f = "spec/features/F-007-refund-api.yaml";
    let text = p.read(f).replace(
        "open_questions: []",
        "open_questions: [\"Partial refunds?\"]",
    );
    p.write(f, &text);
    let (d, r) = p.write_tool("src/refund.rs", "x");
    assert_eq!(d, "deny");
    assert!(r.contains("E-OPEN-QUESTION"), "{r}");
}

#[test]
fn start_refuses_a_failing_feature() {
    let p = Project::new();
    let f = "spec/features/F-007-refund-api.yaml";
    let text = p.read(f).replace(
        "open_questions: []",
        "open_questions: [\"Partial refunds?\"]",
    );
    p.write(f, &text);
    let out = p.start("F-007");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stderr)
        .unwrap()
        .contains("E-OPEN-QUESTION"));
    assert!(!p.path(".tai/active.json").exists());
    assert_eq!(p.start("F-999").status.code(), Some(1));
}

// --- rule files ---

#[test]
fn drafts_may_be_added_and_edited() {
    let p = Project::new();
    let text = p.read(RULES);
    assert_eq!(p.write_tool(RULES, &(text.clone() + DRAFT)).0, "none");
    p.write(RULES, &(text + DRAFT));
    assert_eq!(
        p.edit_tool(
            RULES,
            "original payment method.",
            "original payment method, if still valid."
        )
        .0,
        "none"
    );
    // A brand-new rules file with only drafts.
    assert_eq!(
        p.write_tool(
            "spec/rules/new.yaml",
            &format!("domain: refunds\nrules:{DRAFT}")
        )
        .0,
        "none"
    );
}

#[test]
fn approved_rules_are_frozen() {
    let p = Project::new();
    let (d, r) = p.edit_tool(
        RULES,
        "refund the full amount paid.",
        "refund the full amount paid minus fees.",
    );
    assert_eq!(d, "deny");
    assert!(r.contains("changes approved rule `R-REFUND-002`"), "{r}");

    // Removing an approved rule.
    let text = p.read(RULES);
    let cut = text.find("  - id: R-REFUND-003").unwrap();
    let (d, r) = p.write_tool(RULES, &text[..cut]);
    assert_eq!(d, "deny");
    assert!(r.contains("removes approved rule `R-REFUND-003`"), "{r}");

    // Changing the file domain changes every rule in it.
    assert_eq!(
        p.edit_tool(RULES, "domain: refunds", "domain: other").0,
        "deny"
    );

    // Formatting and comments are free.
    assert_eq!(
        p.edit_tool(RULES, "domain: refunds\n", "domain: refunds # money back\n")
            .0,
        "none"
    );
}

#[test]
fn agents_cannot_approve() {
    let p = Project::new();
    let text = p.read(RULES) + DRAFT;
    p.write(RULES, &text);
    let (d, r) = p.edit_tool(
        RULES,
        "status: draft",
        "status: approved\n    approved_by: [xavier]",
    );
    assert_eq!(d, "deny");
    assert!(
        r.contains("R-REFUND-099") && r.contains("tai approve"),
        "{r}"
    );
    // Adding approvers to a draft also counts.
    assert_eq!(
        p.edit_tool(
            RULES,
            "status: draft",
            "status: draft\n    approved_by: [xavier]"
        )
        .0,
        "deny"
    );
    // A new file with an approved rule.
    let approved = DRAFT.replace(
        "status: draft",
        "status: approved\n    approved_by: [xavier]",
    );
    assert_eq!(
        p.write_tool("spec/rules/new.yaml", &format!("rules:{approved}"))
            .0,
        "deny"
    );
    // MultiEdit is applied in order.
    let (d, _) = p.pre(
        "MultiEdit",
        json!({
            "file_path": p.path(RULES),
            "edits": [
                { "old_string": "original payment method.", "new_string": "card." },
                { "old_string": "status: draft", "new_string": "status: approved" },
            ]
        }),
    );
    assert_eq!(d, "deny");
    let (d, _) = p.pre(
        "MultiEdit",
        json!({
            "file_path": p.path(RULES),
            "edits": [
                { "old_string": "original payment method.", "new_string": "card." },
                { "old_string": "kind: invariant\n    decision: { refund_channel", "new_string": "kind: invariant\n    decision: { refund_channel" },
            ]
        }),
    );
    assert_eq!(d, "none");
}

#[test]
fn unparseable_rules_file_is_allowed_with_a_note() {
    let p = Project::new();
    let (d, r) = p.edit_tool(RULES, "rules:\n", "rules: [\n");
    assert_eq!(d, "note");
    assert!(r.contains("will not parse"), "{r}");
}

#[test]
fn edit_that_cannot_apply_is_left_to_the_tool() {
    let p = Project::new();
    assert_eq!(
        p.edit_tool(RULES, "no such text", "status: approved").0,
        "none"
    );
}

// --- Bash ---

#[test]
fn bash_tai_approve_asks_the_human() {
    let p = Project::new();
    let (d, r) = p.bash("tai approve R-REFUND-099 --by xavier");
    assert_eq!(d, "ask");
    assert!(r.contains("R-REFUND-099") && r.contains("xavier"), "{r}");
    assert_eq!(
        p.bash("cd . && ./target/debug/tai --spec spec approve R-1 --by=x")
            .0,
        "ask"
    );
    assert_eq!(p.bash("tai check --feature F-007").0, "none");
}

#[test]
fn bash_writes_to_guarded_paths_are_denied() {
    let p = Project::new();
    for cmd in [
        "echo '{}' > .tai/active.json",
        "cat >>spec/rules/refunds.yaml <<EOF",
        "sed -i 's/draft/approved/' spec/rules/refunds.yaml",
        "sed -Ei 's/draft/approved/' ./spec/rules/refunds.yaml",
        "perl -pi -e 's/a/b/' spec/rules/refunds.yaml",
        "rm -rf .tai",
        "cp /tmp/x.rs tests/spec/x.rs",
        "echo ok; tee tests/spec/a < x",
        &format!("echo x > {}/.tai/active.json", p.root.display()),
        // deny wins over ask
        "tai approve R-1 --by x && echo y > .tai/active.json",
    ] {
        assert_eq!(p.bash(cmd).0, "deny", "{cmd}");
    }
    for cmd in [
        "sed -n 1,10p spec/rules/refunds.yaml",
        "cat spec/rules/refunds.yaml > /tmp/copy.yaml",
        "cp spec/rules/refunds.yaml /tmp/",
        "cargo test 2>&1 | tail",
        "tai start F-007",
    ] {
        assert_eq!(p.bash(cmd).0, "none", "{cmd}");
    }
}

// --- tai approve ---

#[test]
fn approve_edits_the_rule_in_place() {
    let p = Project::new();
    let text = p.read(RULES) + DRAFT;
    p.write(RULES, &text);
    let out = p.tai(&["approve", "R-REFUND-099", "--by", "xavier"], "");
    assert!(out.status.success(), "{out:?}");
    let after = p.read(RULES);
    assert!(after.contains("# A draft added by an agent."));
    assert!(after.contains("# yaml-language-server"));
    // Only the status line changed, plus the new approvers line.
    let expected = text.replace(
        "    status: draft\n",
        "    status: approved\n    approved_by: [xavier]\n",
    );
    assert_eq!(after, expected);
    // The file still parses and the approval satisfies the policy. (The
    // draft's new decision point is not yet in the transitions; that is a
    // separate error.)
    let check = String::from_utf8(p.tai(&["check"], "").stderr).unwrap();
    assert!(
        !check.contains("E-SCHEMA") && !check.contains("E-APPROVAL"),
        "{check}"
    );
    // Idempotent.
    let out = p.tai(&["approve", "R-REFUND-099", "--by", "xavier"], "");
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .contains("already approved"));
    assert_eq!(p.read(RULES), after);
}

#[test]
fn approve_appends_to_existing_approvers() {
    let p = Project::new();
    p.write(
        "spec/tai.yaml",
        "approvers:\n  default: { required: 2, people: [xavier, finance] }\n",
    );
    let text = p.read(RULES)
        + &DRAFT.replace(
            "status: draft\n",
            "status: draft # pending\n    approved_by:\n      - finance\n    precedence: 0\n",
        );
    p.write(RULES, &text);
    let out = p.tai(&["approve", "R-REFUND-099", "--by", "xavier"], "");
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8(out.stdout).unwrap().contains("2 of 2"));
    let after = p.read(RULES);
    assert!(
        after.contains(
            "    status: approved\n    approved_by: [finance, xavier]\n    precedence: 0\n"
        ),
        "{after}"
    );
}

#[test]
fn approve_validates_the_approver_and_rule() {
    let p = Project::new();
    let text = p.read(RULES) + DRAFT;
    p.write(RULES, &text);
    let out = p.tai(&["approve", "R-REFUND-099", "--by", "claude"], "");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stderr)
        .unwrap()
        .contains("not an approver"));
    assert_eq!(p.read(RULES), text);
    assert_eq!(
        p.tai(&["approve", "R-NOPE", "--by", "xavier"], "")
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn approve_refuses_layouts_it_cannot_edit() {
    let p = Project::new();
    let text = p.read(RULES)
        + "  - { id: R-FLOW, statement: s, kind: invariant, decision: { x: 1 }, examples: [{ then: { x: 1 } }], status: draft }\n";
    p.write(RULES, &text);
    let out = p.tai(&["approve", "R-FLOW", "--by", "xavier"], "");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(p.read(RULES), text);
}

// --- Stop ---

#[test]
fn stop_hook() {
    let p = Project::new();
    assert_eq!(p.stop_hook(false), None);

    assert!(p.start("F-007").status.success());
    assert_eq!(p.stop_hook(false), None);

    let f = "spec/features/F-007-refund-api.yaml";
    let text = p.read(f).replace(
        "open_questions: []",
        "open_questions: [\"Partial refunds?\"]",
    );
    p.write(f, &text);
    let r = p.stop_hook(false).expect("blocks");
    assert!(r.contains("F-007") && r.contains("E-OPEN-QUESTION"), "{r}");
    // Already continuing because of this hook: let Claude stop and report.
    assert_eq!(p.stop_hook(true), None);

    // Without an active feature, only whole-spec errors block.
    p.tai(&["stop"], "");
    assert_eq!(p.stop_hook(false), None);
    let broken = p.read(RULES).replace("    examples:\n      - given: { paid: 120.00 }\n        when: request_refund\n        then: { refund: 120.00 }\n", "");
    p.write(RULES, &broken);
    let r = p.stop_hook(false).expect("blocks");
    assert!(r.contains("E-NO-EXAMPLE"), "{r}");
}

#[test]
fn stop_hook_blocks_when_spec_changed_since_start() {
    let p = Project::new();
    assert!(p.start("F-007").status.success());
    let text = p.read(RULES) + DRAFT;
    p.write(RULES, &text);
    let r = p.stop_hook(false).expect("blocks");
    assert!(r.contains("tai start F-007"), "{r}");
}

/// Configures `tests:` with these commands (runner: none, so only the
/// .feature is generated).
fn with_test_commands(p: &Project, commands: &[&str]) {
    let mut cfg = String::from(
        "approvers:\n  default: { required: 1, people: [xavier] }\ntests:\n  runner: none\n  commands:\n",
    );
    for c in commands {
        cfg.push_str(&format!("    - {}\n", serde_json::to_string(c).unwrap()));
    }
    p.write("spec/tai.yaml", &cfg);
}

#[test]
fn stop_hook_runs_the_generated_tests() {
    let p = Project::new();
    with_test_commands(&p, &["test -f tests/spec/F-007.feature", "echo all good"]);
    assert!(p.start("F-007").status.success());
    assert!(p.path("tests/spec/F-007.feature").is_file());
    assert_eq!(p.stop_hook(false), None);

    // A failing command blocks once, with the tail of its output.
    let failing = "for i in $(seq 1 200); do echo noise $i; done; echo 'AssertionError: refund should be 80.0, got 40' >&2; exit 3";
    with_test_commands(&p, &["echo first command passes", failing]);
    assert!(p.start("F-007").status.success());
    let r = p.stop_hook(false).expect("blocks");
    assert!(r.contains("fail for F-007"), "{r}");
    assert!(r.contains("exit status: 3"), "{r}");
    assert!(r.contains("got 40"), "stderr is in the tail: {r}");
    assert!(r.contains("noise 200") && !r.contains("noise 100\n"), "{r}");
    assert!(r.contains("earlier line(s) cut"), "{r}");
    assert!(!r.contains("first command passes"), "{r}");
    assert!(r.len() < 8000, "truncated: {}", r.len());
    assert_eq!(p.stop_hook(true), None);

    // Stale generated tests block before any command runs.
    with_test_commands(&p, &["echo ok"]);
    assert!(p.start("F-007").status.success());
    p.write("tests/spec/F-007.feature", "Feature: hand-edited\n");
    let r = p.stop_hook(false).expect("blocks");
    assert!(
        r.contains("out of date") && r.contains("tai gen-tests F-007"),
        "{r}"
    );
}

#[test]
fn generated_tests_and_adapter_paths() {
    let p = Project::new();
    // The generated tests are locked; the adapter is the project's to write.
    assert_eq!(p.write_tool("tests/spec/steps.ts", "x").0, "deny");
    assert_eq!(p.write_tool("tests/tai-adapter.ts", "x").0, "none");
    assert_eq!(p.bash("tai gen-tests F-007").0, "none");
}

#[test]
fn malformed_hook_input_fails_closed() {
    let p = Project::new();
    let out = p.tai(&["hook", "pre-tool-use"], "not json");
    assert_eq!(out.status.code(), Some(2));
}
