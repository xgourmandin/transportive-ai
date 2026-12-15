//! `tai gen-tests`: tests generated from the spec, so the implementing
//! agent never writes the tests that judge it.
//!
//! For a feature, tai writes into the first `paths.generated` directory:
//!
//! - `<FEATURE>.feature`: Gherkin, language-agnostic. One `Rule:` per
//!   governing rule, one scenario (outline) per rule, context and example
//!   shape, written in a small fixed step vocabulary (see [`STEPS_DOC`]).
//! - for the `cucumber-js` runner: `steps.ts` (the vocabulary, calling the
//!   project's adapter), `tai-contract.ts` (the adapter's types) and
//!   `<FEATURE>.invariants.test.ts` (fast-check properties for the
//!   invariants, run with `node:test`).
//! - for the `pytest-bdd` runner (see [`crate::testgen_py`]): `conftest.py`
//!   (the vocabulary as pytest-bdd steps), `tai_contract.py`,
//!   `test_<FEATURE>.py` (binds the `.feature`) and
//!   `test_<FEATURE>_invariants.py` (Hypothesis properties).
//! - for the `cucumber-jvm` runner (see [`crate::testgen_kt`]): `TaiSteps.kt`
//!   (the vocabulary as Cucumber-JVM steps, in Kotlin), `TaiContract.kt`,
//!   `TaiCucumberTest.kt` (the JUnit Platform suite running the `.feature`
//!   files) and `<FEATURE>InvariantsTest.kt` (kotest properties).
//!
//! The project provides the adapter at [`adapter_path`]; it is the only
//! test code the agent writes. Everything here is deterministic.

use crate::engine;
use crate::load::Spec;
use crate::model::{Example, Rule, Runner};
use crate::pack;
use crate::testgen_kt;
use crate::testgen_py;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The TypeScript adapter the project writes, relative to the project directory.
pub const ADAPTER_PATH: &str = "tests/tai-adapter.ts";

/// The adapter the project writes for `runner`, relative to the project
/// directory; `None` for the `none` runner (no generated step definitions).
pub fn adapter_path(runner: Runner) -> Option<&'static str> {
    match runner {
        Runner::CucumberJs => Some(ADAPTER_PATH),
        Runner::PytestBdd => Some(testgen_py::ADAPTER_PATH),
        Runner::CucumberJvm => Some(testgen_kt::ADAPTER_PATH),
        Runner::None => None,
    }
}

/// The fixed step vocabulary of the generated `.feature` files.
pub const STEPS_DOC: &str = "\
  Given the context \"<context id>\"          -> adapter.setContext(id)
  And \"<key>\" is <value>                    -> adapter.set(key, value)
  When the action \"<action>\" is performed   -> adapter.perform(action)
  Then \"<key>\" should be <value>            -> deep-equal(await adapter.get(key), value)";

/// A file to generate, with its path relative to the project directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenFile {
    pub path: PathBuf,
    pub content: String,
}

/// Where generated tests go: the first `paths.generated` entry.
pub fn generated_dir(spec: &Spec) -> PathBuf {
    spec.config
        .paths
        .generated
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("tests/spec"))
}

/// The runner configured in `spec/tai.yaml` (`tests.runner`), else the default.
pub fn configured_runner(spec: &Spec) -> Runner {
    spec.config
        .tests
        .as_ref()
        .map(|t| t.runner)
        .unwrap_or_default()
}

/// Generates the test files of a feature. Call only after `check_feature`
/// reports no errors. Fails if a generated `.feature` does not parse as
/// Gherkin (a bug in tai, never in the spec).
pub fn generate(spec: &Spec, feature: &str, runner: Runner) -> Result<Vec<GenFile>, String> {
    let p = pack::build(spec, feature).ok_or_else(|| format!("unknown feature `{feature}`"))?;
    let dir = generated_dir(spec);
    let governs = governing(&p);
    let gherkin = feature_file(spec, &p, &governs);
    if let Err(e) = gherkin::Feature::parse(&gherkin, gherkin::GherkinEnv::default()) {
        return Err(format!(
            "generated {feature}.feature is not valid Gherkin ({e}); please report this as a tai bug"
        ));
    }
    let mut files = vec![GenFile {
        path: dir.join(format!("{feature}.feature")),
        content: gherkin,
    }];
    match runner {
        Runner::CucumberJs => {
            files.push(GenFile {
                path: dir.join("steps.ts"),
                content: steps_ts(&dir),
            });
            files.push(GenFile {
                path: dir.join("tai-contract.ts"),
                content: CONTRACT_TS.to_string(),
            });
            files.push(GenFile {
                path: dir.join(format!("{feature}.invariants.test.ts")),
                content: invariants_ts(spec, &p, &governs, &dir),
            });
        }
        Runner::PytestBdd => files.extend(testgen_py::files(spec, &p, &governs, &dir)),
        Runner::CucumberJvm => files.extend(testgen_kt::files(spec, &p, &governs, &dir)),
        Runner::None => {}
    }
    Ok(files)
}

/// Files on disk that differ from `files` (missing or changed), relative paths.
pub fn drift(root: &Path, files: &[GenFile]) -> Vec<String> {
    files
        .iter()
        .filter_map(|f| match fs::read_to_string(root.join(&f.path)) {
            Ok(text) if text == f.content => None,
            Ok(_) => Some(format!("{} differs", f.path.display())),
            Err(_) => Some(format!("{} is missing", f.path.display())),
        })
        .collect()
}

/// Writes the files that changed. Returns the paths written.
pub fn write(root: &Path, files: &[GenFile]) -> io::Result<Vec<PathBuf>> {
    let mut written = vec![];
    for f in files {
        let path = root.join(&f.path);
        if fs::read_to_string(&path).ok().as_deref() == Some(f.content.as_str()) {
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, &f.content)?;
        written.push(f.path.clone());
    }
    Ok(written)
}

/// Governing rule id -> contexts of the feature (in feature order) where it
/// decides at least one decision point, as `tai resolve` computes it.
fn governing(p: &pack::Pack) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &p.contexts {
        for d in &c.decisions {
            for r in &d.rules {
                let ctxs = out.entry(r.clone()).or_default();
                if !ctxs.contains(&c.id) {
                    ctxs.push(c.id.clone());
                }
            }
        }
    }
    out
}

pub(crate) fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A value as a JSON literal: numbers bare, strings in double quotes.
pub(crate) fn lit(v: &Value) -> String {
    serde_json::to_string(v).expect("JSON values serialize")
}

pub(crate) fn quoted(s: &str) -> String {
    lit(&Value::String(s.to_string()))
}

/// Facts that select a context, including those of the contexts it
/// extends (the farthest ancestor first, nearer ones override).
fn context_facts(spec: &Spec, ctx: &str) -> BTreeMap<String, Value> {
    let mut anc: Vec<(String, usize)> = engine::ancestors(spec, ctx).into_iter().collect();
    anc.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut facts = BTreeMap::new();
    for (id, _) in anc {
        if let Some(c) = spec.contexts.get(&id) {
            facts.extend(c.item.when.clone());
        }
    }
    facts
}

/// Examples grouped by shape (given keys, action, then keys), in order of
/// first appearance; each group becomes one scenario outline.
type Shape = (Vec<String>, Option<String>, Vec<String>);

fn by_shape(rule: &Rule) -> Vec<(Shape, Vec<(usize, &Example)>)> {
    let mut groups: Vec<(Shape, Vec<(usize, &Example)>)> = vec![];
    for (i, e) in rule.examples.iter().enumerate() {
        let shape = (
            e.given.keys().cloned().collect(),
            e.when.clone(),
            e.then.keys().cloned().collect(),
        );
        match groups.iter_mut().find(|(s, _)| *s == shape) {
            Some((_, list)) => list.push((i + 1, e)),
            None => groups.push((shape, vec![(i + 1, e)])),
        }
    }
    groups
}

/// A placeholder-safe column name.
fn column(key: &str) -> String {
    key.chars()
        .map(|c| if "<>|\\".contains(c) { '_' } else { c })
        .collect()
}

/// Escapes a Gherkin table cell.
fn cell(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('\n', "\\n")
}

fn table(rows: &[Vec<String>], indent: &str) -> String {
    let rows: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(|c| cell(c)).collect())
        .collect();
    let widths: Vec<usize> = (0..rows[0].len())
        .map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0))
        .collect();
    let mut s = String::new();
    for r in rows {
        s.push_str(indent);
        s.push('|');
        for (c, w) in r.iter().zip(&widths) {
            let pad = w - c.chars().count();
            let _ = write!(s, " {c}{} |", " ".repeat(pad));
        }
        s.push('\n');
    }
    s
}

fn feature_file(spec: &Spec, p: &pack::Pack, governs: &BTreeMap<String, Vec<String>>) -> String {
    let f = &p.feature;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# GENERATED by tai from spec hash {} — do not edit.",
        p.spec_hash
    );
    let _ = writeln!(s, "# Regenerate with: tai gen-tests {f}");
    s.push_str(
        "# Steps (keys and values are JSON literals: numbers bare, strings in double quotes):\n",
    );
    for line in STEPS_DOC.lines() {
        let _ = writeln!(s, "#   {}", line.trim_start());
    }
    let _ = writeln!(s, "@{f}");
    let _ = writeln!(s, "Feature: {f} {}", one_line(&p.intent));
    for (rule_id, ctxs) in governs {
        let rule = &spec.rules[rule_id].item;
        let _ = writeln!(s, "\n  Rule: {rule_id} {}", one_line(&rule.statement));
        for ctx in ctxs {
            let facts = context_facts(spec, ctx);
            for ((given, when, then), examples) in by_shape(rule) {
                let nums: Vec<String> = examples.iter().map(|(i, _)| i.to_string()).collect();
                let label = if nums.len() == 1 {
                    "example"
                } else {
                    "examples"
                };
                let then_cols: Vec<String> = then
                    .iter()
                    .map(|k| {
                        if given.contains(k) {
                            column(&format!("then {k}"))
                        } else {
                            column(k)
                        }
                    })
                    .collect();
                let outline = !given.is_empty() || !then.is_empty();
                let _ = writeln!(s, "\n    @{rule_id} @{ctx}");
                let _ = writeln!(
                    s,
                    "    {}: {rule_id} {label} {} in {ctx}",
                    if outline {
                        "Scenario Outline"
                    } else {
                        "Scenario"
                    },
                    nums.join(", ")
                );
                let _ = writeln!(s, "      Given the context {}", quoted(ctx));
                for (k, v) in &facts {
                    let _ = writeln!(s, "      And {} is {}", quoted(k), lit(v));
                }
                for k in &given {
                    let _ = writeln!(s, "      And {} is <{}>", quoted(k), column(k));
                }
                if let Some(a) = &when {
                    let _ = writeln!(s, "      When the action {} is performed", quoted(a));
                }
                for (i, (k, col)) in then.iter().zip(&then_cols).enumerate() {
                    let kw = if i == 0 { "Then" } else { "And" };
                    let _ = writeln!(s, "      {kw} {} should be <{col}>", quoted(k));
                }
                if outline {
                    let mut rows = vec![given
                        .iter()
                        .map(|k| column(k))
                        .chain(then_cols.iter().cloned())
                        .collect::<Vec<_>>()];
                    for (_, e) in &examples {
                        rows.push(
                            given
                                .iter()
                                .map(|k| lit(&e.given[k]))
                                .chain(then.iter().map(|k| lit(&e.then[k])))
                                .collect(),
                        );
                    }
                    s.push_str("\n      Examples:\n");
                    s.push_str(&table(&rows, "        "));
                }
            }
        }
    }
    s
}

/// Relative ES module specifier from directory `from` to file `to` (both
/// relative to the project directory).
pub(crate) fn import_path(from: &Path, to: &Path) -> String {
    let norm = |p: &Path| -> Vec<String> {
        p.components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect()
    };
    let (from, to) = (norm(from), norm(to));
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec![];
    if from.len() == common {
        parts.push(".".into());
    }
    parts.extend(std::iter::repeat_n("..".to_string(), from.len() - common));
    parts.extend(to[common..].iter().cloned());
    parts.join("/")
}

/// The adapter's module specifier from the generated dir. Imports keep the
/// `.ts` extension, so Node runs the files directly (type stripping) and
/// TypeScript checks them with `allowImportingTsExtensions`.
fn adapter_import(dir: &Path) -> String {
    import_path(dir, Path::new(ADAPTER_PATH))
}

fn steps_ts(dir: &Path) -> String {
    let mut s = String::from(
        "// GENERATED by tai — do not edit. Regenerate with: tai gen-tests <FEATURE>\n\
         //\n\
         // Step definitions for the fixed vocabulary of the generated .feature files.\n\
         // They only call the project's adapter, ",
    );
    let _ = writeln!(s, "{ADAPTER_PATH} (contract: tai-contract.ts):");
    s.push_str("//\n");
    for line in STEPS_DOC.lines() {
        let _ = writeln!(s, "// {line}");
    }
    s.push_str(
        r#"//
// Keys and values are JSON literals: strings in double quotes, numbers bare
// (120.0 and 120 are the same number), true, false, null, arrays, objects.
// `Then` compares with deep strict equality: numbers exactly, no tolerance.
// adapter.reset() runs before every scenario.
import { Before, Given, Then, When } from "@cucumber/cucumber";
import { deepStrictEqual } from "node:assert/strict";
"#,
    );
    let _ = writeln!(s, "import {{ adapter }} from \"{}\";", adapter_import(dir));
    s.push_str(
        r#"import type { Value } from "./tai-contract.ts";

const json = (literal: string): Value => JSON.parse(literal) as Value;
const name = (literal: string): string => JSON.parse(literal) as string;

Before(async () => {
  await adapter.reset();
});

Given(/^the context ("(?:[^"\\]|\\.)*")$/, async (context: string) => {
  await adapter.setContext(name(context));
});

Given(/^("(?:[^"\\]|\\.)*") is (.+)$/, async (key: string, value: string) => {
  await adapter.set(name(key), json(value));
});

When(/^the action ("(?:[^"\\]|\\.)*") is performed$/, async (action: string) => {
  await adapter.perform(name(action));
});

Then(/^("(?:[^"\\]|\\.)*") should be (.+)$/, async (key: string, value: string) => {
  const actual: unknown = await adapter.get(name(key));
  deepStrictEqual(actual, json(value), `${key} should be ${value}, got ${JSON.stringify(actual)}`);
});
"#,
    );
    s
}

const CONTRACT_TS: &str = r#"// GENERATED by tai — do not edit. Regenerate with: tai gen-tests <FEATURE>
//
// The contract between the generated tests (this directory) and the
// project's adapter, tests/tai-adapter.ts: the only test code the project,
// or its coding agent, writes. The adapter maps the generic steps onto the
// real code. It must call that code, never hold expected outputs.
import type { Arbitrary } from "fast-check";

/** A spec value: what YAML/JSON can express. */
export type Value = null | boolean | number | string | Value[] | { [key: string]: Value };

/** Named facts, as in a rule example's `given`. */
export type Facts = { [key: string]: Value };

/** Exported as `adapter` by tests/tai-adapter.ts. */
export interface Adapter {
  /** Before every scenario: forget everything from the previous one. */
  reset(): void | Promise<void>;
  /** `Given the context "<id>"`: the spec context the scenario runs in. */
  setContext(context: string): void | Promise<void>;
  /** `And "<key>" is <value>`: a context fact or a fact of the example's `given`. */
  set(key: string, value: Value): void | Promise<void>;
  /** `When the action "<action>" is performed`: run the real code. */
  perform(action: string): void | Promise<void>;
  /** `Then "<key>" should be <value>`: the observed value (may be a promise). */
  get(key: string): unknown;
}

/**
 * Exported as `invariants[RULE_ID]` by tests/tai-adapter.ts, one per
 * invariant rule of the feature.
 */
export interface Invariant {
  /** Draws facts in the vocabulary of the rule's examples (`given`). */
  arbitrary: Arbitrary<Facts>;
  /** Runs the real code on the facts in the context; false or a throw fails. */
  holds(facts: Facts, context: string): boolean | void | Promise<boolean | void>;
}

export type Invariants = { [ruleId: string]: Invariant };
"#;

fn invariants_ts(
    spec: &Spec,
    p: &pack::Pack,
    governs: &BTreeMap<String, Vec<String>>,
    dir: &Path,
) -> String {
    let f = &p.feature;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "// GENERATED by tai from spec hash {} — do not edit.",
        p.spec_hash
    );
    let _ = writeln!(s, "// Regenerate with: tai gen-tests {f}");
    s.push_str(
        r#"//
// Property tests for the invariants governing this feature. For each
// invariant and each context, fast-check draws facts from the adapter's
// `invariants[RULE].arbitrary` and requires `invariants[RULE].holds(facts,
// context)` not to return false or throw. The rule's examples (`given`) are
// tried first. On failure fast-check prints the seed and the shrunk facts.
import { test } from "node:test";
import fc from "fast-check";
"#,
    );
    let _ = writeln!(s, "import * as project from \"{}\";", adapter_import(dir));
    s.push_str("import type { Facts, Invariant } from \"./tai-contract.ts\";\n\n");
    s.push_str(
        "const RULES: { id: string; statement: string; contexts: string[]; examples: Facts[] }[] = [\n",
    );
    for inv in &p.invariants {
        let Some(ctxs) = governs.get(&inv.id) else {
            continue;
        };
        let rule = &spec.rules[&inv.id].item;
        let examples: Vec<String> = rule
            .examples
            .iter()
            .map(|e| lit(&serde_json::to_value(&e.given).expect("facts serialize")))
            .collect();
        let _ = writeln!(s, "  {{");
        let _ = writeln!(s, "    id: {},", quoted(&inv.id));
        let _ = writeln!(s, "    statement: {},", quoted(&one_line(&rule.statement)));
        let _ = writeln!(
            s,
            "    contexts: [{}],",
            ctxs.iter()
                .map(|c| quoted(c))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let _ = writeln!(s, "    examples: [{}],", examples.join(", "));
        let _ = writeln!(s, "  }},");
    }
    s.push_str("];\n");
    s.push_str(
        r#"
const invariants = ((project as { invariants?: unknown }).invariants ?? {}) as {
  [id: string]: Invariant | undefined;
};

for (const rule of RULES) {
  for (const context of rule.contexts) {
    test(`${rule.id} holds in ${context}: ${rule.statement}`, async () => {
      const inv = invariants[rule.id];
      if (!inv || typeof inv.holds !== "function" || !inv.arbitrary) {
        throw new Error(
"#,
    );
    let _ = writeln!(
        s,
        "          `{ADAPTER_PATH} must export invariants[\"${{rule.id}}\"] = {{ arbitrary, holds }} (see tai-contract.ts)`,"
    );
    s.push_str(
        r#"        );
      }
      await fc.assert(
        fc.asyncProperty(inv.arbitrary, async (facts) => (await inv.holds(facts, context)) !== false),
        { examples: rule.examples.map((e): [Facts] => [e]) },
      );
    });
  }
}
"#,
    );
    s
}

/// A starting point for the runner's [`adapter_path`], written by
/// `tai gen-tests --init-adapter` only if the file does not exist.
pub fn adapter_template(spec: &Spec, feature: &str, runner: Runner) -> String {
    match runner {
        Runner::PytestBdd => testgen_py::adapter_template(spec, feature),
        Runner::CucumberJvm => testgen_kt::adapter_template(spec, feature),
        _ => adapter_template_ts(spec, feature),
    }
}

fn adapter_template_ts(spec: &Spec, feature: &str) -> String {
    let dir = generated_dir(spec);
    let contract = import_path(
        Path::new(ADAPTER_PATH).parent().unwrap(),
        &dir.join("tai-contract.ts"),
    );
    let mut s = String::from(
        r#"// The adapter between tai's generated tests and this project's code: the
// only test code written by hand (or by the coding agent). The generated
// tests are locked; the verifier reviews this file line by line.
//
// - Map facts and actions onto the REAL code. Never compute or hardcode
//   expected outputs here: the expected values come from the spec.
// - `get` returns what the real code produced, unchanged.
"#,
    );
    let _ = writeln!(
        s,
        "import type {{ Adapter, Facts, Invariants }} from \"{contract}\";\n"
    );
    s.push_str(
        r#"let context = "";
let facts: Facts = {};
let outcome: { [key: string]: unknown } = {};

export const adapter: Adapter = {
  reset() {
    context = "";
    facts = {};
    outcome = {};
  },
  setContext(id) {
    context = id;
  },
  set(key, value) {
    facts[key] = value;
  },
  perform(action) {
    throw new Error(`TODO: call the real code for "${action}" in ${context} with ${JSON.stringify(facts)}`);
  },
  get(key) {
    return outcome[key];
  },
};

export const invariants: Invariants = {
"#,
    );
    if let Some(p) = pack::build(spec, feature) {
        for inv in &p.invariants {
            let _ = writeln!(
                s,
                "  // {}: {}\n  // {:?}: {{ arbitrary: fc.record({{ ... }}), holds: (facts, context) => ... }},",
                inv.id,
                one_line(&inv.statement),
                inv.id
            );
        }
    }
    s.push_str("};\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_paths() {
        let a = Path::new(ADAPTER_PATH);
        assert_eq!(adapter_import(Path::new("tests/spec")), "../tai-adapter.ts");
        assert_eq!(import_path(Path::new("gen"), a), "../tests/tai-adapter.ts");
        assert_eq!(
            import_path(Path::new("tests"), Path::new("tests/spec/x.ts")),
            "./spec/x.ts"
        );
    }

    #[test]
    fn cells_are_escaped() {
        assert_eq!(cell(r#""a|b\c""#), r#""a\|b\\c""#);
    }
}
