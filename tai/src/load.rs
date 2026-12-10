//! Reads a `spec/` directory into an indexed [`Spec`].

use crate::diag::{Code, Diagnostic};
use crate::model::*;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// An item together with the file it was read from.
#[derive(Debug, Clone)]
pub struct Located<T> {
    pub item: T,
    pub file: String,
}

#[derive(Debug, Default)]
pub struct Spec {
    pub root: PathBuf,
    pub config: Config,
    pub contexts: BTreeMap<String, Located<Context>>,
    pub rules: BTreeMap<String, Located<Rule>>,
    pub transitions: BTreeMap<String, Located<Transition>>,
    pub features: BTreeMap<String, Located<Feature>>,
    /// SHA-256 over every spec file, in path order. Recorded in context
    /// packs and traces so a change to the spec is detectable.
    pub hash: String,
}

impl Spec {
    /// Domain of a rule: its own, else its file's, else `default`.
    pub fn domain_of(&self, rule: &Rule) -> String {
        rule.domain.clone().unwrap_or_else(|| "default".into())
    }
}

/// Loads every YAML file under `root`. Problems are returned as diagnostics;
/// the spec contains whatever could be read.
pub fn load(root: &Path) -> (Spec, Vec<Diagnostic>) {
    let mut spec = Spec {
        root: root.to_path_buf(),
        ..Default::default()
    };
    let mut diags = Vec::new();
    let mut hasher = Sha256::new();

    if !root.is_dir() {
        diags.push(Diagnostic::error(
            Code::Schema,
            root.display().to_string(),
            "spec directory not found",
        ));
        return (spec, diags);
    }

    let config_path = root.join("tai.yaml");
    if config_path.is_file() {
        if let Some(cfg) = parse::<Config>(root, &config_path, &mut hasher, &mut diags) {
            spec.config = cfg;
        }
    }

    for path in yaml_files(&root.join("contexts")) {
        if let Some(f) = parse::<ContextsFile>(root, &path, &mut hasher, &mut diags) {
            let file = rel(root, &path);
            for c in f.contexts {
                insert(
                    &mut spec.contexts,
                    c.id.clone(),
                    c,
                    &file,
                    "context",
                    &mut diags,
                );
            }
        }
    }
    for path in yaml_files(&root.join("rules")) {
        if let Some(f) = parse::<RulesFile>(root, &path, &mut hasher, &mut diags) {
            let file = rel(root, &path);
            for mut r in f.rules {
                if r.domain.is_none() {
                    r.domain = f.domain.clone();
                }
                insert(&mut spec.rules, r.id.clone(), r, &file, "rule", &mut diags);
            }
        }
    }
    for path in yaml_files(&root.join("transitions")) {
        if let Some(f) = parse::<TransitionsFile>(root, &path, &mut hasher, &mut diags) {
            let file = rel(root, &path);
            for t in f.transitions {
                insert(
                    &mut spec.transitions,
                    t.id.clone(),
                    t,
                    &file,
                    "transition",
                    &mut diags,
                );
            }
        }
    }
    for path in yaml_files(&root.join("features")) {
        if let Some(f) = parse::<FeatureFile>(root, &path, &mut hasher, &mut diags) {
            let file = rel(root, &path);
            let feat = f.feature;
            insert(
                &mut spec.features,
                feat.id.clone(),
                feat,
                &file,
                "feature",
                &mut diags,
            );
        }
    }

    spec.hash = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    (spec, diags)
}

fn insert<T>(
    map: &mut BTreeMap<String, Located<T>>,
    id: String,
    item: T,
    file: &str,
    what: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if let Some(prev) = map.get(&id) {
        diags.push(Diagnostic::error(
            Code::DuplicateId,
            file,
            format!("{what} `{id}` is already defined in {}", prev.file),
        ));
        return;
    }
    map.insert(
        id,
        Located {
            item,
            file: file.to_string(),
        },
    );
}

fn parse<T: DeserializeOwned>(
    root: &Path,
    path: &Path,
    hasher: &mut Sha256,
    diags: &mut Vec<Diagnostic>,
) -> Option<T> {
    let file = rel(root, path);
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            diags.push(Diagnostic::error(
                Code::Schema,
                &file,
                format!("cannot read: {e}"),
            ));
            return None;
        }
    };
    hasher.update(file.as_bytes());
    hasher.update([0u8]);
    hasher.update(text.as_bytes());
    hasher.update([0u8]);
    match serde_norway::from_str::<T>(&text) {
        Ok(v) => Some(v),
        Err(e) => {
            diags.push(Diagnostic::error(Code::Schema, &file, e.to_string()));
            None
        }
    }
}

/// `*.yaml` and `*.yml` files directly in `dir`, sorted by name.
fn yaml_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && matches!(p.extension().and_then(|e| e.to_str()), Some("yaml" | "yml"))
            })
            .collect(),
        Err(_) => vec![],
    };
    out.sort();
    out
}

fn rel(root: &Path, path: &Path) -> String {
    let base = root.parent().unwrap_or(root);
    path.strip_prefix(base)
        .unwrap_or(path)
        .display()
        .to_string()
}
