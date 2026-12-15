//! Spec data model. These types are the single source of truth for the
//! YAML format: `tai schema` derives the JSON Schemas from them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A map of named facts or decision points to values.
pub type Facts = BTreeMap<String, Value>;

/// `spec/tai.yaml`: project-level configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub approvers: Approvers,
    /// Project directories the Claude Code hooks guard, relative to the
    /// directory that contains the spec directory.
    #[serde(default)]
    pub paths: Paths,
    /// Generated tests and the commands that run them (`tai gen-tests`,
    /// `tai test`, the Stop hook). Absent: `tai start` generates nothing
    /// and the Stop hook runs no tests.
    #[serde(default)]
    pub tests: Option<Tests>,
}

/// `tests:` in `spec/tai.yaml`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tests {
    /// Which runner files `tai gen-tests` writes besides the Gherkin
    /// `.feature` files (default: cucumber-js).
    #[serde(default)]
    pub runner: Runner,
    /// Shell commands run, in order, from the project directory by
    /// `tai test` and the Stop hook. Any non-zero exit fails the run.
    #[serde(default)]
    pub commands: Vec<String>,
}

/// Test runner targeted by the generated step definitions and property tests.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, clap::ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
pub enum Runner {
    /// TypeScript: cucumber-js step definitions and fast-check property tests (node:test).
    #[default]
    CucumberJs,
    /// Python: pytest-bdd step definitions and Hypothesis property tests (pytest).
    PytestBdd,
    /// Kotlin: Cucumber-JVM step definitions and kotest property tests (JUnit Platform).
    CucumberJvm,
    /// Only the language-agnostic `.feature` files.
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Paths {
    /// Business code: edits need an active feature whose check is green.
    #[serde(default = "default_source")]
    pub source: Vec<String>,
    /// Generated from the spec: only tai writes here.
    #[serde(default = "default_generated")]
    pub generated: Vec<String>,
    /// Trace records (`tai trace record`): only tai writes here.
    #[serde(default = "default_trace")]
    pub trace: String,
}

fn default_source() -> Vec<String> {
    vec!["src".into()]
}

fn default_generated() -> Vec<String> {
    vec!["tests/spec".into()]
}

fn default_trace() -> String {
    "trace".into()
}

impl Default for Paths {
    fn default() -> Self {
        Paths {
            source: default_source(),
            generated: default_generated(),
            trace: default_trace(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Approvers {
    /// Policy used for rules whose domain has no override.
    #[serde(default)]
    pub default: ApprovalPolicy,
    /// Per-domain overrides, keyed by domain name.
    #[serde(default)]
    pub domains: BTreeMap<String, ApprovalPolicy>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalPolicy {
    /// Number of distinct approvers an approved rule needs.
    #[serde(default = "one")]
    pub required: usize,
    /// Who may approve. Empty means anyone.
    #[serde(default)]
    pub people: Vec<String>,
}

fn one() -> usize {
    1
}

impl Default for ApprovalPolicy {
    fn default() -> Self {
        ApprovalPolicy {
            required: 1,
            people: vec![],
        }
    }
}

/// `spec/contexts/*.yaml`
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContextsFile {
    pub contexts: Vec<Context>,
}

/// A situation that changes behaviour (contract type, tenant, country...).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub id: String,
    #[serde(default)]
    pub description: Option<String>,
    /// The facts that select this context.
    #[serde(default)]
    pub when: Facts,
    /// Parent contexts: rules that apply to a parent apply here too.
    #[serde(default)]
    pub extends: Vec<String>,
}

/// `spec/rules/*.yaml`
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RulesFile {
    /// Domain applied to every rule in the file that does not set its own.
    #[serde(default)]
    pub domain: Option<String>,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RuleKind {
    /// Holds in every context and can never be overridden.
    Invariant,
    /// Holds only in the contexts listed in `applies_in`.
    Contextual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RuleStatus {
    Draft,
    Approved,
    Deprecated,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub statement: String,
    pub kind: RuleKind,
    #[serde(default)]
    pub applies_in: Vec<String>,
    /// Values this rule sets on named decision points.
    pub decision: Facts,
    #[serde(default)]
    pub examples: Vec<Example>,
    #[serde(default)]
    pub source: Option<Source>,
    pub status: RuleStatus,
    #[serde(default)]
    pub approved_by: Vec<String>,
    #[serde(default)]
    pub domain: Option<String>,
    /// Higher wins when contextual rules disagree in the same context.
    #[serde(default)]
    pub precedence: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Example {
    #[serde(default)]
    pub given: Facts,
    #[serde(default)]
    pub when: Option<String>,
    pub then: Facts,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// code, doc, ticket, interview...
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "ref")]
    pub reference: String,
}

/// `spec/transitions/*.yaml`
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransitionsFile {
    pub transitions: Vec<Transition>,
}

/// Moving an entity from one context to another (e.g. a contract upgrade).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub id: String,
    pub from: String,
    pub to: String,
    /// Decision points whose value must stay the same across the move.
    #[serde(default)]
    pub carries: Vec<String>,
    /// Decision points whose value is expected to change.
    #[serde(default)]
    pub changes: Vec<String>,
    /// The move is not allowed at all.
    #[serde(default)]
    pub forbidden: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `spec/features/*.yaml`
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeatureFile {
    pub feature: Feature,
}

/// One unit of work for the agents.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub id: String,
    pub intent: String,
    pub contexts: Vec<String>,
    pub decision_points: Vec<String>,
    #[serde(default)]
    pub rules: Vec<String>,
    #[serde(default)]
    pub open_questions: Vec<String>,
}
