//! Rule resolution: which rules govern a decision point in a context.

use crate::load::Spec;
use crate::model::{Rule, RuleKind, RuleStatus};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The context itself and every context it extends, transitively, with
/// its distance from `ctx` (0 = the context itself). Cycles are tolerated
/// here; `check` reports them.
pub fn ancestors(spec: &Spec, ctx: &str) -> BTreeMap<String, usize> {
    let mut seen = BTreeMap::new();
    let mut queue = VecDeque::from([(ctx.to_string(), 0usize)]);
    while let Some((id, d)) = queue.pop_front() {
        if seen.contains_key(&id) {
            continue;
        }
        seen.insert(id.clone(), d);
        if let Some(c) = spec.contexts.get(&id) {
            for p in &c.item.extends {
                queue.push_back((p.clone(), d + 1));
            }
        }
    }
    seen
}

/// How specifically a rule applies to a context: `Some(0)` if it names the
/// context itself, `Some(n)` if it names an ancestor n levels up, `None`
/// if it does not apply. Invariants apply everywhere at the lowest
/// specificity.
pub fn specificity(spec: &Spec, rule: &Rule, ctx: &str) -> Option<usize> {
    match rule.kind {
        RuleKind::Invariant => Some(usize::MAX),
        RuleKind::Contextual => {
            let anc = ancestors(spec, ctx);
            rule.applies_in
                .iter()
                .filter_map(|c| anc.get(c).copied())
                .min()
        }
    }
}

/// Result of resolving one decision point in one context.
#[derive(Debug, Clone)]
pub enum Resolution<'a> {
    /// No rule sets this decision point here.
    Gap,
    /// One value wins. `rules` lists every rule that agrees with the winner
    /// at the winning rank; `overridden` the ones it beats.
    Decided {
        value: &'a Value,
        rules: Vec<&'a Rule>,
        overridden: Vec<&'a Rule>,
    },
    /// Rules of equal rank disagree.
    Conflict { rules: Vec<&'a Rule> },
}

/// Rules that are live (not deprecated), apply in `ctx` and set `dp`.
pub fn candidates<'a>(spec: &'a Spec, ctx: &str, dp: &str) -> Vec<(&'a Rule, usize)> {
    spec.rules
        .values()
        .map(|l| &l.item)
        .filter(|r| r.status != RuleStatus::Deprecated && r.decision.contains_key(dp))
        .filter_map(|r| specificity(spec, r, ctx).map(|s| (r, s)))
        .collect()
}

/// Resolves `dp` in `ctx`. Invariants always win (contradicting them is a
/// separate error). Among contextual rules the highest `precedence` wins,
/// then the most specific context.
pub fn resolve<'a>(spec: &'a Spec, ctx: &str, dp: &str) -> Resolution<'a> {
    let cands = candidates(spec, ctx, dp);
    if cands.is_empty() {
        return Resolution::Gap;
    }
    let invariants: Vec<&Rule> = cands
        .iter()
        .filter(|(r, _)| r.kind == RuleKind::Invariant)
        .map(|(r, _)| *r)
        .collect();
    let tier: Vec<&Rule> = if !invariants.is_empty() {
        invariants
    } else {
        let best_prec = cands.iter().map(|(r, _)| r.precedence).max().unwrap();
        let top: Vec<_> = cands
            .iter()
            .filter(|(r, _)| r.precedence == best_prec)
            .collect();
        let best_spec = top.iter().map(|(_, s)| *s).min().unwrap();
        top.iter()
            .filter(|(_, s)| *s == best_spec)
            .map(|(r, _)| *r)
            .collect()
    };
    let values: BTreeSet<String> = tier.iter().map(|r| r.decision[dp].to_string()).collect();
    if values.len() > 1 {
        return Resolution::Conflict { rules: tier };
    }
    let value = &tier[0].decision[dp];
    let tier_ids: BTreeSet<&str> = tier.iter().map(|r| r.id.as_str()).collect();
    let overridden = cands
        .iter()
        .map(|(r, _)| *r)
        .filter(|r| !tier_ids.contains(r.id.as_str()))
        .collect();
    Resolution::Decided {
        value,
        rules: tier,
        overridden,
    }
}

/// Every decision point named by any rule.
pub fn all_decision_points(spec: &Spec) -> BTreeSet<String> {
    spec.rules
        .values()
        .flat_map(|l| l.item.decision.keys().cloned())
        .collect()
}

/// Decision points fixed by an invariant, with the invariant's value.
pub fn invariant_value<'a>(spec: &'a Spec, dp: &str) -> Option<(&'a Rule, &'a Value)> {
    spec.rules
        .values()
        .map(|l| &l.item)
        .filter(|r| r.kind == RuleKind::Invariant && r.status != RuleStatus::Deprecated)
        .find_map(|r| r.decision.get(dp).map(|v| (r, v)))
}

/// Compact display of a decision value.
pub fn show(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
