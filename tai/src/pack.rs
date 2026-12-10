//! The context pack: the only description of the business rules an
//! implementing agent receives for a feature.

use crate::engine::{self, Resolution};
use crate::load::Spec;
use crate::model::{Example, Rule, RuleKind};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize)]
pub struct Pack {
    pub feature: String,
    pub intent: String,
    pub spec_hash: String,
    pub invariants: Vec<PackRule>,
    pub contexts: Vec<PackContext>,
}

#[derive(Debug, Serialize)]
pub struct PackContext {
    pub id: String,
    pub description: Option<String>,
    pub when: BTreeMap<String, Value>,
    pub extends: Vec<String>,
    pub decisions: Vec<PackDecision>,
    pub rules: Vec<PackRule>,
}

#[derive(Debug, Serialize)]
pub struct PackDecision {
    pub decision_point: String,
    pub value: Value,
    pub rules: Vec<String>,
    pub overrides: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PackRule {
    pub id: String,
    pub statement: String,
    pub decision: BTreeMap<String, Value>,
    pub examples: Vec<Example>,
}

impl From<&Rule> for PackRule {
    fn from(r: &Rule) -> Self {
        PackRule {
            id: r.id.clone(),
            statement: r.statement.clone(),
            decision: r.decision.clone(),
            examples: r.examples.clone(),
        }
    }
}

/// Builds the pack. Call only after `check_feature` reports no errors:
/// unresolved cells are skipped here.
pub fn build(spec: &Spec, feat_id: &str) -> Option<Pack> {
    let f = &spec.features.get(feat_id)?.item;
    let mut invariants: BTreeMap<String, PackRule> = BTreeMap::new();
    let mut contexts = Vec::new();
    for ctx_id in &f.contexts {
        let Some(ctx) = spec.contexts.get(ctx_id) else {
            continue;
        };
        let mut decisions = Vec::new();
        let mut rule_ids: BTreeSet<String> = BTreeSet::new();
        for dp in &f.decision_points {
            if let Resolution::Decided {
                value,
                rules,
                overridden,
            } = engine::resolve(spec, ctx_id, dp)
            {
                for r in &rules {
                    if r.kind == RuleKind::Invariant {
                        invariants.insert(r.id.clone(), PackRule::from(*r));
                    } else {
                        rule_ids.insert(r.id.clone());
                    }
                }
                decisions.push(PackDecision {
                    decision_point: dp.clone(),
                    value: value.clone(),
                    rules: rules.iter().map(|r| r.id.clone()).collect(),
                    overrides: overridden.iter().map(|r| r.id.clone()).collect(),
                });
            }
        }
        contexts.push(PackContext {
            id: ctx_id.clone(),
            description: ctx.item.description.clone(),
            when: ctx.item.when.clone(),
            extends: ctx.item.extends.clone(),
            decisions,
            rules: rule_ids
                .iter()
                .map(|id| PackRule::from(&spec.rules[id].item))
                .collect(),
        });
    }
    Some(Pack {
        feature: f.id.clone(),
        intent: f.intent.clone(),
        spec_hash: spec.hash.clone(),
        invariants: invariants.into_values().collect(),
        contexts,
    })
}

pub fn to_markdown(p: &Pack) -> String {
    let mut s = String::new();
    s.push_str(&format!("# Context pack: {}\n\n", p.feature));
    s.push_str(&format!("**Intent:** {}\n\n", p.intent));
    s.push_str(&format!("Spec hash: `{}`\n\n", p.spec_hash));
    s.push_str(
        "These are the only business rules for this feature. Implement exactly these \
         decisions. If a case is not covered here, do not invent a rule: stop and add an \
         `open_questions` entry to the feature. Tag the code that implements a rule with \
         a `@rule <ID>` comment.\n\n",
    );
    if !p.invariants.is_empty() {
        s.push_str("## Invariants (hold in every context, never overridden)\n\n");
        for r in &p.invariants {
            rule_md(&mut s, r);
        }
    }
    for c in &p.contexts {
        s.push_str(&format!("## Context `{}`\n\n", c.id));
        if let Some(d) = &c.description {
            s.push_str(&format!("{d}\n\n"));
        }
        if !c.when.is_empty() {
            let facts: Vec<String> = c
                .when
                .iter()
                .map(|(k, v)| format!("`{k}` = {}", engine::show(v)))
                .collect();
            s.push_str(&format!("Applies when {}.\n\n", facts.join(", ")));
        }
        if !c.extends.is_empty() {
            s.push_str(&format!("Extends {}.\n\n", c.extends.join(", ")));
        }
        s.push_str("| Decision point | Value | Rule |\n| --- | --- | --- |\n");
        for dcs in &c.decisions {
            let mut rule = dcs.rules.join(", ");
            if !dcs.overrides.is_empty() {
                rule.push_str(&format!(" (overrides {})", dcs.overrides.join(", ")));
            }
            s.push_str(&format!(
                "| `{}` | {} | {} |\n",
                dcs.decision_point,
                engine::show(&dcs.value),
                rule
            ));
        }
        s.push('\n');
        for r in &c.rules {
            rule_md(&mut s, r);
        }
    }
    s
}

fn rule_md(s: &mut String, r: &PackRule) {
    s.push_str(&format!("### {}\n\n{}\n\n", r.id, r.statement));
    for (i, e) in r.examples.iter().enumerate() {
        s.push_str(&format!("Example {}:\n", i + 1));
        if !e.given.is_empty() {
            s.push_str(&format!("- given {}\n", facts(&e.given)));
        }
        if let Some(w) = &e.when {
            s.push_str(&format!("- when `{w}`\n"));
        }
        s.push_str(&format!("- then {}\n", facts(&e.then)));
    }
    s.push('\n');
}

fn facts(m: &BTreeMap<String, Value>) -> String {
    m.iter()
        .map(|(k, v)| format!("`{k}` = {}", engine::show(v)))
        .collect::<Vec<_>>()
        .join(", ")
}
