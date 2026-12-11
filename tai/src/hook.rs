//! Decisions for the Claude Code hooks (`tai hook pre-tool-use`, `tai hook stop`).
//!
//! The hook reads Claude Code's JSON event on stdin. Input and output
//! follow https://code.claude.com/docs/en/hooks: `tool_name`, `tool_input`
//! (`file_path`, `content`, `old_string`, `new_string`, `replace_all`,
//! `edits`, `notebook_path`, `command`), `cwd` and `stop_hook_active`.
//! The decision is printed by `main` as JSON on stdout.

use crate::check;
use crate::load;
use crate::model::Config;
use crate::session::{self, Active};
use crate::testgen;
use crate::testrun;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Default, Deserialize)]
pub struct HookInput {
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub tool_input: Value,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub stop_hook_active: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// No opinion: the normal permission flow applies. The note, if any,
    /// is passed to Claude as additional context.
    Allow(Option<String>),
    Deny(String),
    /// The human must confirm in the permission prompt.
    Ask(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum StopDecision {
    Allow,
    Block(String),
}

/// What the hooks guard, resolved for one project.
pub struct Guard {
    /// Project directory: the parent of the spec directory.
    pub root: PathBuf,
    pub spec_dir: PathBuf,
    /// Spec directory relative to `root`.
    spec_rel: PathBuf,
    config: Config,
}

impl Guard {
    /// `None` when the spec directory does not exist: the hooks then allow
    /// everything, so sessions in other repositories are unaffected.
    pub fn new(spec_dir: &Path) -> Option<Guard> {
        if !spec_dir.is_dir() {
            return None;
        }
        let spec_dir = normalize(spec_dir);
        let root = session::project_root(&spec_dir);
        let spec_rel = PathBuf::from(spec_dir.file_name()?);
        let config = fs::read_to_string(spec_dir.join("tai.yaml"))
            .ok()
            .and_then(|t| serde_norway::from_str::<Config>(&t).ok())
            .unwrap_or_default();
        Some(Guard {
            root,
            spec_dir,
            spec_rel,
            config,
        })
    }

    /// Path relative to the project directory, or `None` if outside it.
    fn rel(&self, path: &Path, cwd: &Path) -> Option<PathBuf> {
        let abs = normalize(&cwd.join(path));
        if let Ok(r) = abs.strip_prefix(&self.root) {
            return Some(r.to_path_buf());
        }
        // Symlinked roots (e.g. /tmp on macOS): compare canonical forms of
        // the root and of the nearest existing ancestor.
        let root = self.root.canonicalize().ok()?;
        let mut base = abs.clone();
        let mut tail = vec![];
        while !base.exists() {
            tail.push(base.file_name()?.to_owned());
            base = base.parent()?.to_path_buf();
        }
        let mut canon = base.canonicalize().ok()?;
        for t in tail.into_iter().rev() {
            canon.push(t);
        }
        canon.strip_prefix(&root).ok().map(Path::to_path_buf)
    }

    fn area(&self, rel: &Path) -> Area {
        if rel.starts_with(".tai") {
            return Area::Tai;
        }
        if self
            .config
            .paths
            .generated
            .iter()
            .any(|g| rel.starts_with(normalize(Path::new(g))))
        {
            return Area::Generated;
        }
        if rel.starts_with(normalize(Path::new(&self.config.paths.trace))) {
            return Area::Trace;
        }
        if rel == self.spec_rel.join("tai.yaml") {
            return Area::SpecConfig;
        }
        if rel.parent() == Some(&self.spec_rel.join("rules"))
            && matches!(
                rel.extension().and_then(|e| e.to_str()),
                Some("yaml" | "yml")
            )
        {
            return Area::Rules;
        }
        if self
            .config
            .paths
            .source
            .iter()
            .any(|s| rel.starts_with(normalize(Path::new(s))))
        {
            return Area::Source;
        }
        Area::Other
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Area {
    Tai,
    Generated,
    Trace,
    SpecConfig,
    Rules,
    Source,
    Other,
}

/// Lexical normalization: drops `.` and resolves `..`.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    out
}

pub fn pre_tool_use(g: &Guard, input: &HookInput) -> Decision {
    let cwd = input
        .cwd
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| g.root.clone());
    let ti = &input.tool_input;
    match input.tool_name.as_str() {
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
            let Some(path) = ti["file_path"].as_str().or(ti["notebook_path"].as_str()) else {
                return Decision::Allow(None);
            };
            let Some(rel) = g.rel(Path::new(path), &cwd) else {
                return Decision::Allow(None);
            };
            file_edit(g, input, &cwd.join(path), &rel)
        }
        "Bash" | "PowerShell" => match ti["command"].as_str() {
            Some(cmd) => shell(g, cmd, &cwd),
            None => Decision::Allow(None),
        },
        _ => Decision::Allow(None),
    }
}

fn file_edit(g: &Guard, input: &HookInput, abs: &Path, rel: &Path) -> Decision {
    let shown = rel.display();
    match g.area(rel) {
        Area::Tai => Decision::Deny(format!(
            "`{shown}` is under .tai/, which only tai writes. Use `tai start <FEATURE>` / `tai stop`."
        )),
        Area::Generated => Decision::Deny(format!(
            "`{shown}` is generated from the spec and must not be edited. Change the spec (draft rules, open questions) instead."
        )),
        Area::Trace => Decision::Deny(format!(
            "`{shown}` is a trace record, written only by `tai trace record <FEATURE>` (see /tai:verify). Never edit or delete traces."
        )),
        Area::SpecConfig => Decision::Ask(format!(
            "`{shown}` holds the approval policy (who approves rules). Only a human may change it: confirm only if you asked for this change."
        )),
        Area::Rules => rules_edit(input, abs, rel),
        Area::Source => source_edit(g, rel),
        Area::Other => Decision::Allow(None),
    }
}

fn source_edit(g: &Guard, rel: &Path) -> Decision {
    let shown = rel.display();
    let Some(Active {
        feature, spec_hash, ..
    }) = session::read_active(&g.root)
    else {
        return Decision::Deny(format!(
            "`{shown}` is business code. It may only be written for a feature whose spec check is green: \
             run `tai start <FEATURE>` (see /tai:implement), then implement from .tai/context/<FEATURE>.md. \
             If no feature covers this change, write one first (/tai:feature)."
        ));
    };
    let (spec, diags, _) = session::gate(&g.spec_dir, &feature);
    let errs = session::errors(&diags);
    if !errs.is_empty() {
        let mut msg = format!(
            "`tai check --feature {feature}` fails, so business code cannot be edited. \
             Do not work around it: fix the spec through drafts and open questions, and ask the human for decisions.\n"
        );
        for d in errs {
            let _ = writeln!(msg, "{d}");
        }
        return Decision::Deny(msg.trim_end().to_string());
    }
    if spec.hash != spec_hash {
        return Decision::Deny(format!(
            "The spec changed since `tai start {feature}`: the context pack may be stale. \
             Run `tai start {feature}` again and re-read .tai/context/{feature}.md before editing `{shown}`."
        ));
    }
    Decision::Allow(None)
}

/// The file's content after the tool runs, or `None` if the edit cannot
/// apply (the tool itself will then fail).
fn content_after(input: &HookInput, current: &str) -> Option<String> {
    let ti = &input.tool_input;
    let apply = |text: &str, e: &Value| -> Option<String> {
        let old = e["old_string"].as_str()?;
        let new = e["new_string"].as_str().unwrap_or("");
        if !text.contains(old) {
            return None;
        }
        Some(if e["replace_all"].as_bool().unwrap_or(false) {
            text.replace(old, new)
        } else {
            text.replacen(old, new, 1)
        })
    };
    match input.tool_name.as_str() {
        "Write" => ti["content"].as_str().map(str::to_string),
        "Edit" => apply(current, ti),
        "MultiEdit" => {
            let mut text = current.to_string();
            for e in ti["edits"].as_array()? {
                text = apply(&text, e)?;
            }
            Some(text)
        }
        _ => None,
    }
}

/// Rules of a rules file keyed by id, with the file's `domain` filled in,
/// as generic values so any change is visible.
fn rules_of(text: &str) -> Result<BTreeMap<String, Value>, String> {
    let v: Value = serde_norway::from_str(text).map_err(|e| e.to_string())?;
    let rules = v["rules"].as_array().ok_or("no `rules` list")?;
    let mut out = BTreeMap::new();
    for r in rules {
        let mut r = r.clone();
        let Some(id) = r["id"].as_str().map(str::to_string) else {
            continue;
        };
        if let (Some(obj), Some(d)) = (r.as_object_mut(), v.get("domain")) {
            if !obj.contains_key("domain") && !d.is_null() {
                obj.insert("domain".into(), d.clone());
            }
        }
        out.insert(id, r);
    }
    Ok(out)
}

fn is_approved(r: &Value) -> bool {
    r["status"] == "approved"
}

fn claims_approval(r: &Value) -> bool {
    is_approved(r) || r["approved_by"].as_array().is_some_and(|a| !a.is_empty())
}

fn rules_edit(input: &HookInput, abs: &Path, rel: &Path) -> Decision {
    if input.tool_name == "NotebookEdit" {
        return Decision::Allow(None);
    }
    let current = fs::read_to_string(abs).ok();
    let Some(after) = content_after(input, current.as_deref().unwrap_or("")) else {
        return Decision::Allow(None);
    };
    let new = match rules_of(&after) {
        Ok(m) => m,
        Err(e) => {
            return Decision::Allow(Some(format!(
                "After this edit `{}` will not parse ({e}). tai cannot read it: run `tai check` and fix it.",
                rel.display()
            )))
        }
    };
    // A file that does not parse now has no approvals we can see: every
    // approved rule in the result then counts as newly approved.
    let old = current
        .as_deref()
        .and_then(|t| rules_of(t).ok())
        .unwrap_or_default();

    let mut problems = vec![];
    for (id, o) in old.iter().filter(|(_, r)| is_approved(r)) {
        match new.get(id) {
            Some(n) if n == o => {}
            Some(_) => problems.push(format!("changes approved rule `{id}`")),
            None => problems.push(format!("removes approved rule `{id}`")),
        }
    }
    for (id, n) in new.iter().filter(|(_, r)| claims_approval(r)) {
        let reported = old.get(id).is_some_and(is_approved);
        if !reported && old.get(id) != Some(n) {
            problems.push(format!("marks rule `{id}` approved or adds approvers"));
        }
    }
    if problems.is_empty() {
        return Decision::Allow(None);
    }
    Decision::Deny(format!(
        "This edit of `{}` {}. Approved rules are frozen and only humans approve: \
         add or edit `draft` rules (or open questions) instead, and let the human run \
         `tai approve <RULE_ID> --by <name>` (see /tai:review-spec).",
        rel.display(),
        problems.join("; ")
    ))
}

/// Best-effort screen of shell commands. The real backstop is CI running
/// `tai check`: a determined command can always write files.
fn shell(g: &Guard, cmd: &str, cwd: &Path) -> Decision {
    let mut ask = None;
    for seg in cmd.split([';', '|', '&', '\n']) {
        let toks: Vec<&str> = seg
            .split_whitespace()
            .map(|t| t.trim_matches(|c| c == '"' || c == '\''))
            .collect();
        if let Some(why) = shell_write(g, &toks, cwd) {
            return Decision::Deny(format!(
                "Blocked: this command {why}. .tai/ is written only by tai, generated tests only by \
                 the generator, traces only by `tai trace record`, and spec rule files only through \
                 Edit/Write (so approvals can be checked) or `tai approve`."
            ));
        }
        if ask.is_none() {
            ask = tai_approve(&toks);
        }
    }
    match ask {
        Some(reason) => Decision::Ask(reason),
        None => Decision::Allow(None),
    }
}

fn tai_approve(toks: &[&str]) -> Option<String> {
    let i = toks
        .iter()
        .position(|t| Path::new(t).file_name().is_some_and(|n| n == "tai"))?;
    let j = i + 1 + toks[i + 1..].iter().position(|t| *t == "approve")?;
    let rest = &toks[j + 1..];
    let rule = rest.iter().find(|t| !t.starts_with('-')).unwrap_or(&"?");
    let by = rest
        .iter()
        .position(|t| *t == "--by")
        .and_then(|k| rest.get(k + 1))
        .copied()
        .or_else(|| rest.iter().find_map(|t| t.strip_prefix("--by=")))
        .unwrap_or("?");
    Some(format!(
        "tai approve records a HUMAN approval of business rule {rule} by {by}. \
         Allow only if {by} has reviewed this rule and approves it."
    ))
}

/// Why the command segment writes a guarded path, if it does.
fn shell_write(g: &Guard, toks: &[&str], cwd: &Path) -> Option<String> {
    let guarded = |t: &str| -> Option<String> {
        if t.is_empty() || t.starts_with('-') {
            return None;
        }
        let rel = g.rel(Path::new(t), cwd)?;
        match g.area(&rel) {
            Area::Tai | Area::Generated | Area::Trace | Area::Rules => {
                Some(rel.display().to_string())
            }
            _ => None,
        }
    };
    // Redirections: `> f`, `>> f`, `>f`, `2>f`, `&>f`.
    for (k, t) in toks.iter().enumerate() {
        if let Some(pos) = t.find('>') {
            let target = t[pos..].trim_start_matches(['>', '|']);
            let target = if target.is_empty() {
                toks.get(k + 1).copied().unwrap_or("")
            } else {
                target
            };
            if let Some(p) = guarded(target) {
                return Some(format!("redirects output into `{p}`"));
            }
        }
    }
    let mut words = toks
        .iter()
        .copied()
        .skip_while(|t| t.contains('=') || *t == "sudo" || *t == "env");
    let prog = words.next()?;
    let prog = Path::new(prog).file_name()?.to_str()?;
    let args: Vec<&str> = words.collect();
    // `-i`, `-i.bak`, `--in-place`, or a short-flag cluster such as `-Ei`, `-pi`.
    let in_place = args.iter().any(|a| {
        a.starts_with("--in-place")
            || (a.starts_with('-') && !a.starts_with("--") && a.contains('i'))
    });
    let hit = match prog {
        "sed" | "perl" if in_place => args.iter().find_map(|a| guarded(a)),
        "tee" | "rm" | "rmdir" | "touch" | "truncate" | "mv" | "chmod" | "unlink" | "mkdir" => {
            args.iter().find_map(|a| guarded(a))
        }
        "cp" | "install" | "ln" | "rsync" => args
            .iter()
            .rev()
            .find(|a| !a.starts_with('-'))
            .and_then(|a| guarded(a)),
        _ => None,
    };
    hit.map(|p| format!("modifies `{p}` with `{prog}`"))
}

pub fn stop(g: &Guard, input: &HookInput) -> StopDecision {
    // Some failures need a human (an open question, an approval). Block
    // once; when Claude is already continuing because of this hook, let it
    // stop and report instead of looping.
    if input.stop_hook_active {
        return StopDecision::Allow;
    }
    if let Some(active) = session::read_active(&g.root) {
        let f = &active.feature;
        let (spec, diags, _) = session::gate(&g.spec_dir, f);
        let errs = session::errors(&diags);
        if !errs.is_empty() {
            let mut msg = format!(
                "Active feature {f} fails `tai check --feature {f}`. Fix what you can; if a fix needs a \
                 human decision (open question, approval), stop and tell the user exactly what is needed.\n"
            );
            for d in errs {
                let _ = writeln!(msg, "{d}");
            }
            return StopDecision::Block(msg.trim_end().to_string());
        }
        if spec.hash != active.spec_hash {
            return StopDecision::Block(format!(
                "The spec changed since `tai start {f}`. Run `tai start {f}` again and check the code \
                 still matches .tai/context/{f}.md (or `tai stop` if the feature is done)."
            ));
        }
        // The tests generated from the spec (`tests:` in spec/tai.yaml).
        match testrun::run(&spec, &g.spec_dir, f, true) {
            testrun::Outcome::NotConfigured | testrun::Outcome::Passed => {}
            testrun::Outcome::Stale(files) => {
                return StopDecision::Block(format!(
                    "The generated tests for {f} are out of date ({}). Run `tai gen-tests {f}` \
                     (never edit them by hand), then make them pass.",
                    files.join(", ")
                ));
            }
            testrun::Outcome::Failed {
                command,
                status,
                output,
            } => {
                return StopDecision::Block(format!(
                    "The tests generated from the spec fail for {f}: `{command}` ({status}). \
                     Fix the business code or the adapter ({}) so it calls the real \
                     code; never edit the generated tests. If a test looks wrong, the spec is wrong: \
                     tell the user instead of working around it. Output (tail):\n{}",
                    testgen::adapter_path(testgen::configured_runner(&spec))
                        .unwrap_or("the project's step definitions"),
                    testrun::tail(&output)
                ));
            }
        }
        return StopDecision::Allow;
    }
    let (spec, mut diags) = load::load(&g.spec_dir);
    diags.extend(check::check_spec(&spec));
    let errs = session::errors(&diags);
    if errs.is_empty() {
        return StopDecision::Allow;
    }
    let mut msg = String::from(
        "`tai check` reports spec errors. Fix them (drafts, examples, references) or, if they need a \
         human decision, tell the user exactly what is needed.\n",
    );
    for d in errs {
        let _ = writeln!(msg, "{d}");
    }
    StopDecision::Block(msg.trim_end().to_string())
}
