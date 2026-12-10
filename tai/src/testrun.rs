//! `tai test` and the Stop hook's test run: the generated tests must be
//! current (`gen-tests --check`), then the configured `tests.commands` run
//! from the project directory.

use crate::load::Spec;
use crate::session;
use crate::testgen;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

/// Lines and bytes of failing output kept in a Stop hook reason.
const TAIL_LINES: usize = 60;
const TAIL_BYTES: usize = 6000;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// No `tests:` in `spec/tai.yaml`.
    NotConfigured,
    Passed,
    /// The generated files on disk are not what `tai gen-tests` writes.
    Stale(Vec<String>),
    /// A command failed. `output` is its combined stdout and stderr when
    /// captured, else empty (it was streamed).
    Failed {
        command: String,
        status: String,
        output: String,
    },
}

/// Runs the tests of `feature`. The caller has gated the feature. With
/// `capture`, command output is collected (for the Stop hook, whose stdout
/// is the decision JSON); otherwise it is streamed.
pub fn run(spec: &Spec, spec_dir: &Path, feature: &str, capture: bool) -> Outcome {
    let Some(tests) = &spec.config.tests else {
        return Outcome::NotConfigured;
    };
    let root = session::project_root(spec_dir);
    let files = match testgen::generate(spec, feature, tests.runner) {
        Ok(f) => f,
        Err(e) => return Outcome::Stale(vec![e]),
    };
    let stale = testgen::drift(&root, &files);
    if !stale.is_empty() {
        return Outcome::Stale(stale);
    }
    for cmd in &tests.commands {
        if !capture {
            eprintln!("$ {cmd}");
        }
        match exec(cmd, &root, capture) {
            Ok((status, _)) if status.success() => {}
            Ok((status, output)) => {
                return Outcome::Failed {
                    command: cmd.clone(),
                    status: status.to_string(),
                    output,
                }
            }
            Err(e) => {
                return Outcome::Failed {
                    command: cmd.clone(),
                    status: format!("could not start: {e}"),
                    output: String::new(),
                }
            }
        }
    }
    Outcome::Passed
}

/// Runs one test command from `root`. With `capture`, returns its combined
/// output (stdin closed, `NO_COLOR` set); otherwise the output is streamed.
pub fn exec(cmd: &str, root: &Path, capture: bool) -> std::io::Result<(ExitStatus, String)> {
    let mut c = shell(cmd, capture);
    c.current_dir(root);
    if capture {
        c.env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map(|o| (o.status, String::from_utf8_lossy(&o.stdout).into_owned()))
    } else {
        c.status().map(|s| (s, String::new()))
    }
}

/// The command through the platform shell. When capturing, stderr is
/// merged into stdout by the shell so the output keeps its order.
fn shell(cmd: &str, capture: bool) -> Command {
    let script = if capture {
        if cfg!(windows) {
            format!("({cmd}) 2>&1")
        } else {
            format!("exec 2>&1\n{cmd}")
        }
    } else {
        cmd.to_string()
    };
    if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(script);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(script);
        c
    }
}

/// The last lines of `output`, at most [`TAIL_LINES`] lines and about
/// [`TAIL_BYTES`] bytes, with a marker when something was cut.
pub fn tail(output: &str) -> String {
    let lines: Vec<&str> = output.trim_end().lines().collect();
    let mut start = lines.len().saturating_sub(TAIL_LINES);
    let size = |from: usize| lines[from..].iter().map(|l| l.len() + 1).sum::<usize>();
    while start + 1 < lines.len() && size(start) > TAIL_BYTES {
        start += 1;
    }
    let mut kept: Vec<String> = lines[start..].iter().map(|l| l.to_string()).collect();
    let mut cut_note = (start > 0).then(|| format!("[... {start} earlier line(s) cut ...]"));
    if let Some(last) = kept.last_mut() {
        if last.len() > TAIL_BYTES {
            // One huge line: keep its end, on a char boundary.
            let mut cut = last.len() - TAIL_BYTES;
            while !last.is_char_boundary(cut) {
                cut += 1;
            }
            *last = last[cut..].to_string();
            cut_note = Some("[... output cut ...]".into());
        }
    }
    match cut_note {
        Some(n) => format!("{n}\n{}", kept.join("\n")),
        None => kept.join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_keeps_the_end() {
        let out: String = (1..=100).map(|i| format!("line {i}\n")).collect();
        let t = tail(&out);
        assert!(t.starts_with("[... 40 earlier line(s) cut ...]"), "{t}");
        assert!(t.ends_with("line 100"));
        assert_eq!(tail("a\nb\n"), "a\nb");
        let huge = "é".repeat(10_000);
        assert!(tail(&huge).len() <= TAIL_BYTES + 64);
    }
}
