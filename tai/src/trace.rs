//! Traceability: every change leaves a trace record, so that when a rule
//! changes you can list the code, tests and features to look at again.
//!
//! - A rule's *fingerprint* is a hash of its meaning (statement, kind,
//!   contexts, decision, examples, precedence), independent of the whole
//!   spec hash and of its approval metadata.
//! - `@rule <ID>` tags in the source dirs mark the code that implements a
//!   rule.
//! - `tai trace record` writes `<paths.trace>/<FEATURE>/<stamp>-<hash>.json`:
//!   the feature's governing rules with their fingerprints, tags and
//!   generated scenarios, the test results and the verifier's verdicts.
//! - A feature is *stale* when its latest trace no longer matches the
//!   spec: a rule's fingerprint changed, a rule was removed, or the set of
//!   rules governing the feature changed.
//!
//! Everything here is deterministic except the recording time and the git
//! commit, which are data in the trace.

use crate::diag::{Code, Diagnostic, Severity};
use crate::load::Spec;
use crate::model::{Rule, RuleKind};
use crate::pack;
use crate::testgen;
use crate::testrun;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

/// Version of the trace file format.
pub const SCHEMA_VERSION: u32 = 1;

/// Directories never scanned for tags, wherever they appear.
const SKIP_DIRS: &[&str] = &["node_modules", "target", ".git", ".tai"];

/// Files larger than this are not scanned for tags.
const MAX_SCAN_BYTES: u64 = 2 * 1024 * 1024;

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ---------------------------------------------------------------- fingerprints

/// Stable hash of a rule's meaning: canonical JSON of its statement
/// (whitespace-normalized), kind, `applies_in` (as a set), decision,
/// examples and precedence. Status, approvers, source and domain are left
/// out: approving a rule does not change what the code must do.
pub fn fingerprint(rule: &Rule) -> String {
    let mut applies = rule.applies_in.clone();
    applies.sort();
    applies.dedup();
    let v = serde_json::json!({
        "statement": rule.statement.split_whitespace().collect::<Vec<_>>().join(" "),
        "kind": rule.kind,
        "applies_in": applies,
        "decision": rule.decision,
        "examples": rule.examples,
        "precedence": rule.precedence,
    });
    let mut s = String::new();
    canonical(&v, &mut s);
    sha256_hex(s.as_bytes())[..16].to_string()
}

/// JSON with sorted object keys and integral numbers written as integers
/// (`120.0` and `120` are the same number, as in the generated tests).
fn canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            out.push('{');
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap());
                out.push(':');
                canonical(&m[k], out);
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(x, out);
            }
            out.push(']');
        }
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e15 => {
                out.push_str(&format!("{}", f as i64))
            }
            _ => out.push_str(&n.to_string()),
        },
        other => out.push_str(&other.to_string()),
    }
}

/// The rules governing a feature: those that decide at least one of its
/// decision points in one of its contexts, as `tai resolve` computes it.
pub fn governing(spec: &Spec, feature: &str) -> BTreeSet<String> {
    let Some(p) = pack::build(spec, feature) else {
        return BTreeSet::new();
    };
    p.contexts
        .iter()
        .flat_map(|c| c.decisions.iter())
        .flat_map(|d| d.rules.iter().cloned())
        .collect()
}

// ------------------------------------------------------------------------ tags

/// One `@rule <ID>` tag.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Tag {
    /// Relative to the project directory, `/`-separated.
    pub file: String,
    pub line: usize,
    /// The rule id (for unknown tags: the token as written, trailing
    /// punctuation removed).
    pub rule: String,
}

impl Tag {
    pub fn location(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

#[derive(Debug, Default)]
pub struct TagScan {
    /// Tags naming a rule of the spec, sorted by file and line.
    pub tags: Vec<Tag>,
    /// Tags naming no rule of the spec.
    pub unknown: Vec<Tag>,
}

impl TagScan {
    pub fn locations(&self, rule: &str) -> Vec<String> {
        self.tags
            .iter()
            .filter(|t| t.rule == rule)
            .map(Tag::location)
            .collect()
    }
}

/// Raw `@rule` tokens of a text: (1-based line, token). The tag is `@rule`
/// not preceded by a word character, then whitespace, then the token up
/// to the next whitespace. Any comment syntax works.
pub fn raw_tags(text: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    if !text.contains("@rule") {
        return out;
    }
    for (i, line) in text.lines().enumerate() {
        let mut from = 0;
        while let Some(pos) = line[from..].find("@rule") {
            let at = from + pos;
            from = at + "@rule".len();
            let before_ok = line[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
            let rest = &line[from..];
            if !before_ok || !rest.starts_with(char::is_whitespace) {
                continue;
            }
            if let Some(token) = rest.split_whitespace().next() {
                out.push((i + 1, token.to_string()));
            }
        }
    }
    out
}

/// The rule id a token names: the token itself if it is a known id, else
/// the token with trailing punctuation removed (`R-1:` -> `R-1`).
fn resolve_token(token: &str, spec: &Spec) -> Result<String, String> {
    let mut t = token;
    loop {
        if spec.rules.contains_key(t) {
            return Ok(t.to_string());
        }
        match t.char_indices().next_back() {
            Some((i, c)) if ":,;.)]}*/>\"'`".contains(c) && i > 0 => t = &t[..i],
            _ => return Err(t.to_string()),
        }
    }
}

/// Lexical normalization of a configured relative path: drops `.`.
fn clean(p: &str) -> PathBuf {
    Path::new(p)
        .components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect()
}

fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Is `rel` (relative to the project directory) in one of the source dirs,
/// outside the generated and trace dirs and the always-skipped dirs?
fn is_scanned(spec: &Spec, rel: &Path) -> bool {
    let paths = &spec.config.paths;
    paths.source.iter().any(|s| rel.starts_with(clean(s)))
        && !paths.generated.iter().any(|g| rel.starts_with(clean(g)))
        && !rel.starts_with(clean(&paths.trace))
        && !rel
            .components()
            .any(|c| SKIP_DIRS.iter().any(|s| c.as_os_str() == *s))
}

/// Files under `dir`, recursively, sorted; symlinks are not followed.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            walk(&e.path(), out);
        } else if ft.is_file() {
            out.push(e.path());
        }
    }
}

fn read_small(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_SCAN_BYTES {
        return None;
    }
    String::from_utf8(fs::read(path).ok()?).ok()
}

/// Tags of one file, split into known and unknown rules.
fn scan_file(spec: &Spec, rel: &str, text: &str, scan: &mut TagScan) {
    for (line, token) in raw_tags(text) {
        match resolve_token(&token, spec) {
            Ok(rule) => scan.tags.push(Tag {
                file: rel.to_string(),
                line,
                rule,
            }),
            Err(rule) => scan.unknown.push(Tag {
                file: rel.to_string(),
                line,
                rule,
            }),
        }
    }
}

/// Scans the source dirs (`paths.source`) for `@rule` tags, skipping
/// `node_modules`, `target`, `.git`, `.tai`, the generated dirs and the
/// trace dir, files over 2 MiB and files that are not UTF-8.
pub fn scan_tags(spec: &Spec, root: &Path) -> TagScan {
    let mut files = vec![];
    for s in &spec.config.paths.source {
        let p = root.join(clean(s));
        if p.is_file() {
            files.push(p);
        } else {
            walk(&p, &mut files);
        }
    }
    let rels: BTreeSet<PathBuf> = files
        .iter()
        .filter_map(|f| f.strip_prefix(root).ok().map(Path::to_path_buf))
        .filter(|r| is_scanned(spec, r))
        .collect();
    let mut scan = TagScan::default();
    for rel in rels {
        if let Some(text) = read_small(&root.join(&rel)) {
            scan_file(spec, &slash(&rel), &text, &mut scan);
        }
    }
    scan.tags.sort();
    scan.unknown.sort();
    scan
}

/// Diagnostics for tags that name no rule.
pub fn unknown_tag_diags(scan: &TagScan, severity: Severity) -> Vec<Diagnostic> {
    scan.unknown
        .iter()
        .map(|t| {
            let (code, msg) = (
                match severity {
                    Severity::Error => Code::UnknownTagError,
                    Severity::Warning => Code::UnknownTag,
                },
                format!("`@rule {}` names no rule of the spec", t.rule),
            );
            Diagnostic {
                severity,
                code,
                file: t.location(),
                message: msg,
            }
        })
        .collect()
}

// ------------------------------------------------------------------- scenarios

/// A generated test that exercises a rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct Scenario {
    /// `file:line`, relative to the project directory.
    pub location: String,
    pub name: String,
}

/// (rule or tag, scenario) pairs of a generated file: `@<RULE>` tags of
/// the scenarios of a `.feature` file, and the invariants of a generated
/// `*.invariants.test.ts`.
pub fn scenarios_in(file: &str, text: &str) -> Vec<(String, Scenario)> {
    let mut out = vec![];
    if file.ends_with(".feature") {
        let mut tags: Vec<String> = vec![];
        for (i, line) in text.lines().enumerate() {
            let t = line.trim();
            if t.starts_with('@') {
                tags.extend(
                    t.split_whitespace()
                        .filter_map(|w| w.strip_prefix('@'))
                        .map(str::to_string),
                );
            } else if let Some(rest) = t
                .strip_prefix("Scenario Outline:")
                .or_else(|| t.strip_prefix("Scenario Template:"))
                .or_else(|| t.strip_prefix("Scenario:"))
                .or_else(|| t.strip_prefix("Example:"))
            {
                for tag in tags.drain(..) {
                    out.push((
                        tag,
                        Scenario {
                            location: format!("{file}:{}", i + 1),
                            name: rest.trim().to_string(),
                        },
                    ));
                }
            } else if !t.is_empty() && !t.starts_with('#') {
                tags.clear();
            }
        }
    } else if file.ends_with(".invariants.test.ts") {
        for (i, line) in text.lines().enumerate() {
            let Some(rest) = line.trim().strip_prefix("id: ") else {
                continue;
            };
            if let Ok(id) = serde_json::from_str::<String>(rest.trim_end_matches(',')) {
                out.push((
                    id,
                    Scenario {
                        location: format!("{file}:{}", i + 1),
                        name: "property test (fast-check), in every context of the feature".into(),
                    },
                ));
            }
        }
    }
    out
}

/// Scenarios on disk in the generated dirs. With a feature, only its own
/// files (`<F>.feature`, `<F>.invariants.test.ts`); else every generated
/// `.feature` and `.invariants.test.ts`.
pub fn scenarios_on_disk(
    spec: &Spec,
    root: &Path,
    feature: Option<&str>,
) -> Vec<(String, Scenario)> {
    let mut files = vec![];
    for g in &spec.config.paths.generated {
        let dir = root.join(clean(g));
        match feature {
            Some(f) => {
                files.push(dir.join(format!("{f}.feature")));
                files.push(dir.join(format!("{f}.invariants.test.ts")));
            }
            None => walk(&dir, &mut files),
        }
    }
    let mut out = vec![];
    for f in files {
        let Ok(rel) = f.strip_prefix(root) else {
            continue;
        };
        let rel = slash(rel);
        if !(rel.ends_with(".feature") || rel.ends_with(".invariants.test.ts")) {
            continue;
        }
        if let Some(text) = read_small(&f) {
            out.extend(scenarios_in(&rel, &text));
        }
    }
    out
}

// ------------------------------------------------------------------ trace file

/// A trace record: `<paths.trace>/<FEATURE>/<stamp>-<hash>.json`.
///
/// The trace is written before the commit that carries it, so it records
/// the commit it was made on (`parent_commit`); the commit links back with
/// the trailer `Trace: <path>` (see `tai trace trailers`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Trace {
    /// Trace format version (1).
    pub schema: u32,
    pub feature: String,
    pub intent: String,
    pub contexts: Vec<String>,
    /// Hash of the whole spec when recorded.
    pub spec_hash: String,
    /// UTC, RFC 3339.
    pub recorded_at: String,
    /// `git rev-parse HEAD` when recorded: the parent of the commit that
    /// adds this file. Null outside git.
    pub parent_commit: Option<String>,
    /// Tests passed (or none are configured) and every verdict, if any,
    /// is `satisfied`. False only with `--allow-failing`.
    pub ok: bool,
    /// The rules governing the feature, by id.
    pub rules: Vec<TraceRule>,
    pub tests: TestRecord,
    /// The verifier's per-rule verdicts (`--verdicts`), if given.
    pub verdicts: Option<Vec<Verdict>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TraceRule {
    pub id: String,
    pub kind: RuleKind,
    /// The rule's fingerprint when recorded (see `tai impact`).
    pub fingerprint: String,
    /// `@rule` tags in the source dirs: `file:line`.
    pub tags: Vec<String>,
    /// Generated scenarios and property tests that exercise the rule.
    pub scenarios: Vec<Scenario>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TestRecord {
    pub result: TestResult,
    /// Generated files that differed from the spec (result `stale`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale: Vec<String>,
    /// `tests.commands`, in order.
    pub commands: Vec<CommandRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TestResult {
    Passed,
    Failed,
    /// The generated tests on disk are not what `tai gen-tests` writes.
    Stale,
    /// No `tests:` in spec/tai.yaml.
    NotConfigured,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CommandRecord {
    pub command: String,
    pub result: CommandResult,
    #[serde(default)]
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CommandResult {
    Passed,
    Failed,
    /// An earlier command failed.
    NotRun,
}

/// One verdict of the `tai-verifier` subagent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Verdict {
    pub rule: String,
    pub verdict: VerdictKind,
    /// `path:line` and a one-line reason.
    #[serde(default)]
    pub evidence: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum VerdictKind {
    #[serde(rename = "satisfied")]
    Satisfied,
    #[serde(rename = "violated")]
    Violated,
    #[serde(rename = "not evidenced", alias = "not_evidenced")]
    NotEvidenced,
}

/// A trace read from disk.
#[derive(Debug, Clone)]
pub struct Stored {
    /// Relative to the project directory, `/`-separated.
    pub path: String,
    pub trace: Trace,
}

/// The trace directory, relative to the project directory.
pub fn trace_dir(spec: &Spec) -> PathBuf {
    clean(&spec.config.paths.trace)
}

/// Every trace under the trace dir, sorted by feature directory and file
/// name (that is, by recording time within a feature). Unreadable files are
/// returned as `E-TRACE` diagnostics.
pub fn load_traces(spec: &Spec, root: &Path) -> (Vec<Stored>, Vec<Diagnostic>) {
    let mut files = vec![];
    walk(&root.join(trace_dir(spec)), &mut files);
    let mut out = vec![];
    let mut diags = vec![];
    for f in files {
        if f.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let rel = slash(f.strip_prefix(root).unwrap_or(&f));
        let parsed = fs::read_to_string(&f)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
            .and_then(|v| {
                if v["schema"] != SCHEMA_VERSION {
                    return Err(format!(
                        "unsupported trace schema {} (this tai reads {SCHEMA_VERSION})",
                        v["schema"]
                    ));
                }
                serde_json::from_value::<Trace>(v).map_err(|e| e.to_string())
            });
        match parsed {
            Ok(trace) => {
                let dir = f.parent().and_then(|p| p.file_name());
                if dir.is_none_or(|d| d != trace.feature.as_str()) {
                    diags.push(Diagnostic::error(
                        Code::Trace,
                        &rel,
                        format!(
                            "trace of `{}` is not in a directory named after it",
                            trace.feature
                        ),
                    ));
                    continue;
                }
                out.push(Stored { path: rel, trace });
            }
            Err(e) => diags.push(Diagnostic::error(
                Code::Trace,
                &rel,
                format!("cannot read trace: {e}"),
            )),
        }
    }
    (out, diags)
}

/// The latest trace of each feature (the last by file name).
pub fn latest(traces: &[Stored]) -> BTreeMap<String, &Stored> {
    let mut out = BTreeMap::new();
    for s in traces {
        out.insert(s.trace.feature.clone(), s);
    }
    out
}

/// Why a trace no longer matches the spec (empty: it is current).
pub fn staleness(spec: &Spec, t: &Trace) -> Vec<String> {
    if !spec.features.contains_key(&t.feature) {
        return vec![format!("feature {} is no longer in the spec", t.feature)];
    }
    let mut reasons = vec![];
    for r in &t.rules {
        match spec.rules.get(&r.id) {
            None => reasons.push(format!("{} was removed from the spec", r.id)),
            Some(l) => {
                let now = fingerprint(&l.item);
                if now != r.fingerprint {
                    reasons.push(format!(
                        "{} changed (fingerprint {} -> {now})",
                        r.id, r.fingerprint
                    ));
                }
            }
        }
    }
    let recorded: BTreeSet<&str> = t.rules.iter().map(|r| r.id.as_str()).collect();
    let now = governing(spec, &t.feature);
    for id in &now {
        if !recorded.contains(id.as_str()) {
            reasons.push(format!(
                "{id} now governs {} but is not in the trace",
                t.feature
            ));
        }
    }
    for id in recorded {
        if !now.contains(id) && spec.rules.contains_key(id) {
            reasons.push(format!("{id} no longer governs {}", t.feature));
        }
    }
    reasons
}

/// `W-STALE` (or `E-STALE` with `as_error`) for each feature whose latest
/// trace is stale, optionally only for one feature. Unreadable traces are
/// reported too (as warnings unless `as_error`).
pub fn stale_diags(
    spec: &Spec,
    root: &Path,
    only: Option<&str>,
    as_error: bool,
) -> Vec<Diagnostic> {
    let (traces, mut load_diags) = load_traces(spec, root);
    let mut out = vec![];
    if !as_error {
        for d in &mut load_diags {
            d.severity = Severity::Warning;
            d.code = Code::Stale;
        }
    }
    if only.is_none() {
        out.extend(load_diags);
    }
    for (feature, s) in latest(&traces) {
        if only.is_some_and(|f| f != feature) {
            continue;
        }
        let reasons = staleness(spec, &s.trace);
        if reasons.is_empty() {
            continue;
        }
        let msg = format!(
            "feature {feature} is stale: its latest trace no longer matches the spec ({}). \
             Re-verify it (/tai:verify {feature}) and run `tai trace record {feature}`",
            reasons.join("; ")
        );
        out.push(if as_error {
            Diagnostic::error(Code::StaleError, &s.path, msg)
        } else {
            Diagnostic::warning(Code::Stale, &s.path, msg)
        });
    }
    out
}

// ----------------------------------------------------------------- recording

/// Runs the feature's tests like `tai test` (generated files current, then
/// each command, streamed), recording every command. Stops at the first
/// failure; later commands are recorded as `not_run`.
pub fn run_tests(spec: &Spec, spec_dir: &Path, feature: &str) -> TestRecord {
    let Some(tests) = &spec.config.tests else {
        return TestRecord {
            result: TestResult::NotConfigured,
            stale: vec![],
            commands: vec![],
        };
    };
    let root = crate::session::project_root(spec_dir);
    let not_run = |c: &String| CommandRecord {
        command: c.clone(),
        result: CommandResult::NotRun,
        exit_code: None,
    };
    let stale = match testgen::generate(spec, feature, tests.runner) {
        Ok(files) => testgen::drift(&root, &files),
        Err(e) => vec![e],
    };
    if !stale.is_empty() {
        return TestRecord {
            result: TestResult::Stale,
            stale,
            commands: tests.commands.iter().map(not_run).collect(),
        };
    }
    let mut result = TestResult::Passed;
    let mut commands = vec![];
    for cmd in &tests.commands {
        if result != TestResult::Passed {
            commands.push(not_run(cmd));
            continue;
        }
        eprintln!("$ {cmd}");
        let (passed, exit_code) = match testrun::exec(cmd, &root, false) {
            Ok((status, _)) => (status.success(), status.code()),
            Err(e) => {
                eprintln!("could not start `{cmd}`: {e}");
                (false, None)
            }
        };
        if !passed {
            result = TestResult::Failed;
        }
        commands.push(CommandRecord {
            command: cmd.clone(),
            result: if passed {
                CommandResult::Passed
            } else {
                CommandResult::Failed
            },
            exit_code,
        });
    }
    TestRecord {
        result,
        stale: vec![],
        commands,
    }
}

/// Reads verdicts (a JSON array of `{rule, verdict, evidence}`) and checks
/// each names a rule governing the feature, once.
pub fn parse_verdicts(text: &str, spec: &Spec, feature: &str) -> Result<Vec<Verdict>, String> {
    let mut v: Vec<Verdict> = serde_json::from_str(text).map_err(|e| {
        format!("verdicts must be a JSON array of {{\"rule\", \"verdict\" (satisfied | violated | not evidenced), \"evidence\"}}: {e}")
    })?;
    let gov = governing(spec, feature);
    let mut seen = BTreeSet::new();
    for x in &v {
        if !gov.contains(&x.rule) {
            return Err(format!(
                "verdict for `{}`, which does not govern {feature}",
                x.rule
            ));
        }
        if !seen.insert(x.rule.clone()) {
            return Err(format!("two verdicts for `{}`", x.rule));
        }
    }
    v.sort_by(|a, b| a.rule.cmp(&b.rule));
    Ok(v)
}

/// Builds the trace of a feature. Call only after the feature check passed.
pub fn build(
    spec: &Spec,
    root: &Path,
    feature: &str,
    tests: TestRecord,
    verdicts: Option<Vec<Verdict>>,
    scan: &TagScan,
) -> Trace {
    let f = &spec.features[feature].item;
    let scenarios = scenarios_on_disk(spec, root, Some(feature));
    let rules = governing(spec, feature)
        .into_iter()
        .filter_map(|id| spec.rules.get(&id).map(|l| (id, &l.item)))
        .map(|(id, rule)| TraceRule {
            kind: rule.kind,
            fingerprint: fingerprint(rule),
            tags: scan.locations(&id),
            scenarios: scenarios
                .iter()
                .filter(|(r, _)| *r == id)
                .map(|(_, s)| s.clone())
                .collect(),
            id,
        })
        .collect();
    let mut t = Trace {
        schema: SCHEMA_VERSION,
        feature: feature.to_string(),
        intent: f.intent.clone(),
        contexts: f.contexts.clone(),
        spec_hash: spec.hash.clone(),
        recorded_at: crate::session::now_rfc3339(),
        parent_commit: git_head(root),
        ok: false,
        rules,
        tests,
        verdicts,
    };
    t.ok = failures(&t).is_empty();
    t
}

/// What makes a trace a failing one: failed or stale tests, verdicts other
/// than `satisfied`, governing rules without a verdict (when verdicts are
/// given).
pub fn failures(t: &Trace) -> Vec<String> {
    let mut out = vec![];
    match t.tests.result {
        TestResult::Passed | TestResult::NotConfigured => {}
        TestResult::Stale => out.push(format!(
            "the generated tests are out of date ({}): run `tai gen-tests {}`",
            t.tests.stale.join(", "),
            t.feature
        )),
        TestResult::Failed => {
            for c in t
                .tests
                .commands
                .iter()
                .filter(|c| c.result == CommandResult::Failed)
            {
                out.push(format!(
                    "test command `{}` failed (exit code {})",
                    c.command,
                    c.exit_code.map_or("none".into(), |c| c.to_string())
                ));
            }
        }
    }
    if let Some(vs) = &t.verdicts {
        for v in vs {
            if v.verdict != VerdictKind::Satisfied {
                let kind = serde_json::to_value(v.verdict).unwrap();
                out.push(format!(
                    "{}: {} ({})",
                    v.rule,
                    kind.as_str().unwrap_or_default(),
                    v.evidence
                ));
            }
        }
        for r in &t.rules {
            if !vs.iter().any(|v| v.rule == r.id) {
                out.push(format!("{}: no verdict", r.id));
            }
        }
    }
    out
}

/// Writes the trace as `<trace dir>/<FEATURE>/<YYYYMMDDTHHMMSSZ>-<hash>.json`,
/// where `<hash>` is the start of the SHA-256 of the file's content. File
/// names sort by recording time. Returns the path relative to `root`.
pub fn write(spec: &Spec, root: &Path, t: &Trace) -> io::Result<String> {
    let text = serde_json::to_string_pretty(t).map_err(io::Error::other)? + "\n";
    let hash = &sha256_hex(text.as_bytes())[..12];
    let stamp = t.recorded_at.replace(['-', ':'], "");
    let rel = trace_dir(spec)
        .join(&t.feature)
        .join(format!("{stamp}-{hash}.json"));
    let path = root.join(&rel);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, text)?;
    Ok(slash(&rel))
}

/// The commit trailers for a trace: `Feature:`, `Rules:` and `Trace:`.
pub fn trailers(s: &Stored) -> String {
    let rules: Vec<&str> = s.trace.rules.iter().map(|r| r.id.as_str()).collect();
    format!(
        "Feature: {}\nRules: {}\nTrace: {}\n",
        s.trace.feature,
        rules.join(", "),
        s.path
    )
}

// ---------------------------------------------------------------------- git

fn git(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

fn git_line(dir: &Path, args: &[&str]) -> Option<String> {
    let out = String::from_utf8(git(dir, args)?).ok()?;
    let line = out.trim();
    (!line.is_empty()).then(|| line.to_string())
}

fn git_paths(dir: &Path, args: &[&str]) -> Option<BTreeSet<String>> {
    let out = git(dir, args)?;
    Some(
        out.split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect(),
    )
}

fn git_head(root: &Path) -> Option<String> {
    git_line(root, &["rev-parse", "--verify", "--quiet", "HEAD"])
}

// ------------------------------------------------------------------- impact

#[derive(Debug, Serialize)]
pub struct Impact {
    pub rule: String,
    /// False when the rule is not (or no longer) in the spec.
    pub in_spec: bool,
    pub statement: Option<String>,
    pub fingerprint: Option<String>,
    pub features: Vec<ImpactFeature>,
    /// `@rule` tags: `file:line`.
    pub tags: Vec<String>,
    pub scenarios: Vec<Scenario>,
    pub traces: Vec<ImpactTrace>,
}

#[derive(Debug, Serialize)]
pub struct ImpactFeature {
    pub id: String,
    /// Listed in the feature's `rules`.
    pub cites: bool,
    /// Decides one of the feature's decision points in one of its contexts.
    pub governed: bool,
    /// `current`, `stale` or `untraced`: the state of the feature's latest trace.
    pub status: &'static str,
    pub latest_trace: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ImpactTrace {
    pub path: String,
    pub feature: String,
    pub recorded_at: String,
    /// The feature's latest trace (older ones are history).
    pub latest: bool,
    pub recorded_fingerprint: String,
    /// `current` (the rule's fingerprint still matches), `stale` (the rule
    /// changed) or `removed` (the rule is no longer in the spec).
    pub state: &'static str,
}

/// Everything that depends on a rule.
pub fn impact(spec: &Spec, root: &Path, rule: &str) -> Impact {
    let current = spec.rules.get(rule).map(|l| fingerprint(&l.item));
    let (traces, _) = load_traces(spec, root);
    let latest = latest(&traces);
    let mut features = vec![];
    for (id, l) in &spec.features {
        let cites = l.item.rules.iter().any(|r| r == rule);
        let governed = governing(spec, id).contains(rule);
        let traced = latest
            .get(id)
            .is_some_and(|s| s.trace.rules.iter().any(|r| r.id == rule));
        if !(cites || governed || traced) {
            continue;
        }
        let (status, latest_trace) = match latest.get(id) {
            None => ("untraced", None),
            Some(s) if staleness(spec, &s.trace).is_empty() => ("current", Some(s.path.clone())),
            Some(s) => ("stale", Some(s.path.clone())),
        };
        features.push(ImpactFeature {
            id: id.clone(),
            cites,
            governed,
            status,
            latest_trace,
        });
    }
    let traces = traces
        .iter()
        .filter_map(|s| {
            let r = s.trace.rules.iter().find(|r| r.id == rule)?;
            Some(ImpactTrace {
                path: s.path.clone(),
                feature: s.trace.feature.clone(),
                recorded_at: s.trace.recorded_at.clone(),
                latest: latest
                    .get(&s.trace.feature)
                    .is_some_and(|l| l.path == s.path),
                recorded_fingerprint: r.fingerprint.clone(),
                state: match &current {
                    None => "removed",
                    Some(f) if *f == r.fingerprint => "current",
                    Some(_) => "stale",
                },
            })
        })
        .collect();
    let mut scenarios: Vec<Scenario> = scenarios_on_disk(spec, root, None)
        .into_iter()
        .filter(|(r, _)| r == rule)
        .map(|(_, s)| s)
        .collect();
    scenarios.sort();
    Impact {
        rule: rule.to_string(),
        in_spec: current.is_some(),
        statement: spec.rules.get(rule).map(|l| l.item.statement.clone()),
        fingerprint: current,
        features,
        tags: scan_tags(spec, root).locations(rule),
        scenarios,
        traces,
    }
}

pub fn impact_text(i: &Impact) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    match (&i.statement, &i.fingerprint) {
        (Some(st), Some(fp)) => {
            let _ = writeln!(s, "{}: {}\nfingerprint: {fp}", i.rule, st.trim());
        }
        _ => {
            let _ = writeln!(s, "{}: not in the spec", i.rule);
        }
    }
    let none = |s: &mut String, empty: bool| {
        if empty {
            s.push_str("  (none)\n");
        }
    };
    s.push_str("\nFeatures:\n");
    for f in &i.features {
        let how: Vec<&str> = [(f.cites, "cites"), (f.governed, "governed")]
            .iter()
            .filter(|(b, _)| *b)
            .map(|(_, w)| *w)
            .collect();
        let _ = writeln!(
            s,
            "  {} ({}): {}{}",
            f.id,
            if how.is_empty() {
                "traced only".to_string()
            } else {
                how.join(", ")
            },
            f.status,
            f.latest_trace
                .as_deref()
                .map(|p| format!(", latest trace {p}"))
                .unwrap_or_default()
        );
    }
    none(&mut s, i.features.is_empty());
    s.push_str("\nSource tags:\n");
    for t in &i.tags {
        let _ = writeln!(s, "  {t}");
    }
    none(&mut s, i.tags.is_empty());
    s.push_str("\nGenerated tests:\n");
    for sc in &i.scenarios {
        let _ = writeln!(s, "  {}  {}", sc.location, sc.name);
    }
    none(&mut s, i.scenarios.is_empty());
    s.push_str("\nTraces:\n");
    for t in &i.traces {
        let _ = writeln!(
            s,
            "  {} ({}, recorded {}{}): {}",
            t.path,
            t.feature,
            t.recorded_at,
            if t.latest { ", latest" } else { "" },
            match t.state {
                "current" => format!("current (fingerprint {})", t.recorded_fingerprint),
                other => format!(
                    "{other} (recorded fingerprint {}, now {})",
                    t.recorded_fingerprint,
                    i.fingerprint.as_deref().unwrap_or("none")
                ),
            }
        );
    }
    none(&mut s, i.traces.is_empty());
    s
}

// -------------------------------------------------------------------- verify

/// `tai trace verify`: errors for stale or unreadable traces and for tags
/// naming unknown rules; with `since`, also for files changed since the
/// merge base of `since` and HEAD that carry `@rule` tags no trace added
/// since then covers. Returns the diagnostics and notes; `Err` when
/// `since` cannot be resolved.
pub fn verify(
    spec: &Spec,
    root: &Path,
    since: Option<&str>,
) -> Result<(Vec<Diagnostic>, Vec<String>), String> {
    let mut notes = vec![];
    let (traces, mut diags) = load_traces(spec, root);
    diags.extend(
        stale_diags(spec, root, None, true)
            .into_iter()
            .filter(|d| d.code == Code::StaleError),
    );
    for (feature, s) in latest(&traces) {
        if !s.trace.ok {
            diags.push(Diagnostic::warning(
                Code::TraceFailing,
                &s.path,
                format!(
                    "the latest trace of {feature} was recorded with failures (--allow-failing)"
                ),
            ));
        }
    }
    let scan = scan_tags(spec, root);
    diags.extend(unknown_tag_diags(&scan, Severity::Error));
    if let Some(since) = since {
        match since_check(spec, root, since, &traces)? {
            Ok(d) => diags.extend(d),
            Err(note) => notes.push(note),
        }
    }
    Ok((diags, notes))
}

/// The `--since` part of verify. Outer `Err`: bad ref. Inner `Err`: git is
/// not usable here (a note; the check is skipped).
#[allow(clippy::type_complexity)]
fn since_check(
    spec: &Spec,
    root: &Path,
    since: &str,
    traces: &[Stored],
) -> Result<Result<Vec<Diagnostic>, String>, String> {
    let skipped = |why: &str| Ok(Err(format!("--since {since} skipped: {why}")));
    let Some(top) = git_line(root, &["rev-parse", "--show-toplevel"]) else {
        return skipped("git is not available or this is not a git repository");
    };
    let (Ok(top), Ok(abs_root)) = (Path::new(&top).canonicalize(), root.canonicalize()) else {
        return skipped("cannot resolve the repository paths");
    };
    let Ok(prefix) = abs_root.strip_prefix(&top).map(Path::to_path_buf) else {
        return skipped("the project is outside the git work tree");
    };
    let Some(base) = git_line(&top, &["merge-base", since, "HEAD"]) else {
        return Err(format!(
            "cannot find the merge base of `{since}` and HEAD: unknown ref, or a shallow clone (fetch the full history, e.g. actions/checkout with fetch-depth: 0)"
        ));
    };
    let mut changed = git_paths(&top, &["diff", "--name-only", "-z", &base]).unwrap_or_default();
    changed.extend(
        git_paths(&top, &["ls-files", "-z", "--others", "--exclude-standard"]).unwrap_or_default(),
    );
    let trace_prefix = slash(&prefix.join(trace_dir(spec)));
    let old_traces = git_paths(
        &top,
        &[
            "ls-tree",
            "-r",
            "--name-only",
            "-z",
            &base,
            "--",
            &trace_prefix,
        ],
    )
    .unwrap_or_default();
    let covered: BTreeSet<&str> = traces
        .iter()
        .filter(|s| !old_traces.contains(&slash(&prefix.join(&s.path))))
        .flat_map(|s| s.trace.rules.iter().map(|r| r.id.as_str()))
        .collect();

    let mut by_rule: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in spec.features.keys() {
        for r in governing(spec, f) {
            by_rule.entry(r).or_default().push(f.clone());
        }
    }
    let mut diags = vec![];
    for p in changed {
        let Ok(rel) = Path::new(&p).strip_prefix(&prefix) else {
            continue;
        };
        if !is_scanned(spec, rel) {
            continue;
        }
        let Some(text) = read_small(&root.join(rel)) else {
            continue;
        };
        let mut scan = TagScan::default();
        scan_file(spec, &slash(rel), &text, &mut scan);
        let uncovered: BTreeSet<&str> = scan
            .tags
            .iter()
            .map(|t| t.rule.as_str())
            .filter(|r| !covered.contains(r))
            .collect();
        if uncovered.is_empty() {
            continue;
        }
        let features: BTreeSet<&str> = uncovered
            .iter()
            .flat_map(|r| by_rule.get(*r).into_iter().flatten())
            .map(String::as_str)
            .collect();
        let hint = if features.is_empty() {
            "no feature is governed by them: write one (/tai:feature)".to_string()
        } else {
            let fs: Vec<&str> = features.into_iter().collect();
            format!(
                "verify and record the feature(s) governed by them: `tai trace record {}`",
                fs.join("`, `tai trace record ")
            )
        };
        diags.push(Diagnostic::error(
            Code::Untraced,
            slash(rel),
            format!(
                "changed since {since} and tagged with {}, but no trace recorded since then covers them; {hint}",
                uncovered.into_iter().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    Ok(Ok(diags))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_tags_find_tokens_in_any_comment_syntax() {
        let text = "// @rule R-1: x\n# @rule R-2\n/* @rule\tR-3 */ x@rule R-4\n-- @rules R-5\n@rule R-6, and @rule R-7";
        let tags = raw_tags(text);
        assert_eq!(
            tags,
            vec![
                (1, "R-1:".to_string()),
                (2, "R-2".to_string()),
                (3, "R-3".to_string()),
                (5, "R-6,".to_string()),
                (5, "R-7".to_string()),
            ]
        );
    }

    #[test]
    fn canonical_json_sorts_keys_and_unifies_numbers() {
        let mut a = String::new();
        canonical(&serde_json::json!({"b": 120.0, "a": [1.5, "x"]}), &mut a);
        assert_eq!(a, r#"{"a":[1.5,"x"],"b":120}"#);
    }

    #[test]
    fn scenarios_of_feature_and_property_files() {
        let feature = "@F-1\nFeature: F\n\n  Rule: R-1 x\n\n    @R-1 @ctx\n    Scenario Outline: R-1 example 1 in ctx\n      Given x\n";
        let s = scenarios_in("tests/spec/F-1.feature", feature);
        let tags: Vec<&str> = s.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(tags, ["R-1", "ctx"]);
        assert_eq!(s[0].1.location, "tests/spec/F-1.feature:7");
        assert_eq!(s[0].1.name, "R-1 example 1 in ctx");
        let ts = "const rules = [\n  {\n    id: \"R-9\",\n  },\n];\n";
        let s = scenarios_in("tests/spec/F-1.invariants.test.ts", ts);
        assert_eq!(s[0].0, "R-9");
        assert_eq!(s[0].1.location, "tests/spec/F-1.invariants.test.ts:3");
    }
}
