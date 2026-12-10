//! The active feature: the one feature an agent may write business code for.
//!
//! `tai start` records it in `<project>/.tai/active.json` next to its context
//! pack. The project directory is the directory that contains the spec
//! directory. Only tai writes `.tai/`; the hooks refuse agent edits there.

use crate::check::{self, Cell};
use crate::diag::{self, Diagnostic};
use crate::load::{self, Spec};
use crate::pack;
use crate::testgen;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// `.tai/active.json`
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Active {
    pub feature: String,
    /// Spec hash at `tai start`. Any later spec change means the context
    /// pack may be stale, so source edits are refused until a new start.
    pub spec_hash: String,
    /// UTC, RFC 3339.
    pub started_at: String,
}

/// The project directory: the parent of the spec directory.
pub fn project_root(spec_dir: &Path) -> PathBuf {
    match spec_dir.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

pub fn tai_dir(root: &Path) -> PathBuf {
    root.join(".tai")
}

pub fn active_path(root: &Path) -> PathBuf {
    tai_dir(root).join("active.json")
}

pub fn context_path(root: &Path, feature: &str) -> PathBuf {
    tai_dir(root).join("context").join(format!("{feature}.md"))
}

pub fn read_active(root: &Path) -> Option<Active> {
    let text = fs::read_to_string(active_path(root)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Removes the active feature. Returns the one that was active, if any.
pub fn clear_active(root: &Path) -> io::Result<Option<Active>> {
    let prev = read_active(root);
    match fs::remove_file(active_path(root)) {
        Ok(()) => Ok(prev),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The feature gate as `tai check --feature` runs it: load problems plus
/// the feature check.
pub fn gate(spec_dir: &Path, feature: &str) -> (Spec, Vec<Diagnostic>, Vec<Cell>) {
    let (spec, mut diags) = load::load(spec_dir);
    let (d, cells) = check::check_feature(&spec, feature);
    diags.extend(d);
    (spec, diags, cells)
}

pub fn errors(diags: &[Diagnostic]) -> Vec<&Diagnostic> {
    diags
        .iter()
        .filter(|d| d.severity == diag::Severity::Error)
        .collect()
}

pub enum Started {
    Ok {
        active: Active,
        pack_path: PathBuf,
        /// Generated test files rewritten by this start (only when
        /// `tests:` is configured), relative to the project directory.
        generated: Vec<PathBuf>,
        spec: Box<Spec>,
        diags: Vec<Diagnostic>,
        cells: Vec<Cell>,
    },
    /// The feature check failed; nothing was written.
    Failed {
        spec: Box<Spec>,
        diags: Vec<Diagnostic>,
        cells: Vec<Cell>,
    },
}

/// Gates the feature and, if clean, writes its context pack, regenerates
/// its tests when `tests:` is configured (so the agent always starts from
/// the current locked tests), and makes it the active feature.
pub fn start(spec_dir: &Path, feature: &str) -> io::Result<Started> {
    let (spec, diags, cells) = gate(spec_dir, feature);
    if diag::has_errors(&diags) {
        return Ok(Started::Failed {
            spec: Box::new(spec),
            diags,
            cells,
        });
    }
    let root = project_root(spec_dir);
    let p = pack::build(&spec, feature).expect("feature exists after a clean check");
    let generated = match &spec.config.tests {
        Some(t) => {
            let files = testgen::generate(&spec, feature, t.runner).map_err(io::Error::other)?;
            testgen::write(&root, &files)?
        }
        None => vec![],
    };
    let pack_path = context_path(&root, feature);
    fs::create_dir_all(pack_path.parent().unwrap())?;
    // Keep tai's working files out of version control by default.
    let ignore = tai_dir(&root).join(".gitignore");
    if !ignore.exists() {
        fs::write(&ignore, "*\n")?;
    }
    fs::write(&pack_path, pack::to_markdown(&p))?;
    let active = Active {
        feature: feature.to_string(),
        spec_hash: spec.hash.clone(),
        started_at: now_rfc3339(),
    };
    fs::write(
        active_path(&root),
        serde_json::to_string_pretty(&active).unwrap() + "\n",
    )?;
    Ok(Started::Ok {
        active,
        pack_path,
        generated,
        spec: Box::new(spec),
        diags,
        cells,
    })
}

/// The current UTC time, RFC 3339, to the second.
pub fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}
