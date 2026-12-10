//! The checks behind `tai check`. Everything here is deterministic: the
//! same spec always yields the same diagnostics, in the same order.

use crate::diag::{Code, Diagnostic};
use crate::engine::{self, Resolution};
use crate::load::Spec;
use crate::model::{Feature, RuleKind, RuleStatus};
use std::collections::{BTreeMap, BTreeSet};

/// Whole-spec checks: references, cycles, examples, approvals, conflicts,
/// invariant overrides and transitions.
pub fn check_spec(spec: &Spec) -> Vec<Diagnostic> {
    let mut d = Vec::new();
    check_contexts(spec, &mut d);
    check_rules(spec, &mut d);
    check_conflicts(spec, &mut d);
    check_transitions(spec, &mut d);
    check_feature_refs(spec, &mut d);
    d
}

fn check_contexts(spec: &Spec, d: &mut Vec<Diagnostic>) {
    for (id, c) in &spec.contexts {
        for p in &c.item.extends {
            if !spec.contexts.contains_key(p) {
                d.push(Diagnostic::error(
                    Code::Dangling,
                    &c.file,
                    format!("context `{id}` extends unknown context `{p}`"),
                ));
            }
        }
        if reaches(spec, id, id) {
            d.push(Diagnostic::error(
                Code::Cycle,
                &c.file,
                format!("context `{id}` extends itself through its parents"),
            ));
        }
    }
}

/// True if following `extends` from `from`'s parents leads to `target`.
fn reaches(spec: &Spec, from: &str, target: &str) -> bool {
    let mut stack: Vec<&str> = spec
        .contexts
        .get(from)
        .map(|c| c.item.extends.iter().map(|s| s.as_str()).collect())
        .unwrap_or_default();
    let mut seen = BTreeSet::new();
    while let Some(id) = stack.pop() {
        if id == target {
            return true;
        }
        if !seen.insert(id) {
            continue;
        }
        if let Some(c) = spec.contexts.get(id) {
            stack.extend(c.item.extends.iter().map(|s| s.as_str()));
        }
    }
    false
}

fn check_rules(spec: &Spec, d: &mut Vec<Diagnostic>) {
    let cfg = &spec.config.approvers;
    for (id, l) in &spec.rules {
        let r = &l.item;
        let f = &l.file;
        if r.decision.is_empty() {
            d.push(Diagnostic::error(
                Code::Schema,
                f,
                format!("rule `{id}` sets no decision"),
            ));
        }
        match r.kind {
            RuleKind::Invariant if !r.applies_in.is_empty() => d.push(Diagnostic::error(
                Code::Schema,
                f,
                format!("invariant `{id}` holds in every context; remove `applies_in`"),
            )),
            RuleKind::Contextual if r.applies_in.is_empty() => d.push(Diagnostic::error(
                Code::Schema,
                f,
                format!("contextual rule `{id}` needs `applies_in`"),
            )),
            _ => {}
        }
        for c in &r.applies_in {
            if !spec.contexts.contains_key(c) {
                d.push(Diagnostic::error(
                    Code::Dangling,
                    f,
                    format!("rule `{id}` applies in unknown context `{c}`"),
                ));
            }
        }
        if r.examples.is_empty() {
            d.push(Diagnostic::error(
                Code::NoExample,
                f,
                format!("rule `{id}` has no example; examples become the generated tests"),
            ));
        }
        if r.status == RuleStatus::Approved {
            let domain = spec.domain_of(r);
            let policy = cfg.domains.get(&domain).unwrap_or(&cfg.default);
            let approvers: BTreeSet<&String> = r.approved_by.iter().collect();
            if approvers.len() < policy.required {
                d.push(Diagnostic::error(
                    Code::Approval,
                    f,
                    format!(
                        "rule `{id}` is approved by {} of {} required approver(s) for domain `{domain}`",
                        approvers.len(),
                        policy.required
                    ),
                ));
            }
            if !policy.people.is_empty() {
                for a in &approvers {
                    if !policy.people.contains(a) {
                        d.push(Diagnostic::error(
                            Code::Approval,
                            f,
                            format!("rule `{id}`: `{a}` is not an approver for domain `{domain}`"),
                        ));
                    }
                }
            }
        } else if !r.approved_by.is_empty() && r.status == RuleStatus::Draft {
            d.push(Diagnostic::warning(
                Code::Approval,
                f,
                format!("draft rule `{id}` lists approvers but is not approved"),
            ));
        }
    }
}

/// Conflicts between rules and contradictions of invariants, checked in
/// every defined context. Each problem is reported once, naming the
/// contexts where it occurs.
fn check_conflicts(spec: &Spec, d: &mut Vec<Diagnostic>) {
    let dps = engine::all_decision_points(spec);
    // (dp, sorted rule ids) -> contexts
    let mut conflicts: BTreeMap<(String, Vec<String>), Vec<String>> = BTreeMap::new();
    for ctx in spec.contexts.keys() {
        for dp in &dps {
            if let Resolution::Conflict { rules } = engine::resolve(spec, ctx, dp) {
                let mut ids: Vec<String> = rules.iter().map(|r| r.id.clone()).collect();
                ids.sort();
                conflicts
                    .entry((dp.clone(), ids))
                    .or_default()
                    .push(ctx.clone());
            }
        }
    }
    for ((dp, ids), ctxs) in conflicts {
        let all_approved = ids
            .iter()
            .all(|i| spec.rules[i].item.status == RuleStatus::Approved);
        let file = &spec.rules[&ids[0]].file;
        let vals: Vec<String> = ids
            .iter()
            .map(|i| {
                format!(
                    "{} = {}",
                    i,
                    engine::show(&spec.rules[i].item.decision[&dp])
                )
            })
            .collect();
        let msg = format!(
            "`{dp}` is set differently by {} in context(s) {}; set `precedence` or narrow `applies_in`",
            vals.join(", "),
            ctxs.join(", ")
        );
        d.push(if all_approved {
            Diagnostic::error(Code::Conflict, file, msg)
        } else {
            Diagnostic::warning(
                Code::Conflict,
                file,
                format!("{msg} (involves draft rules)"),
            )
        });
    }

    // Contextual rules must not contradict invariants, in any context.
    for (id, l) in &spec.rules {
        let r = &l.item;
        if r.kind != RuleKind::Contextual || r.status == RuleStatus::Deprecated {
            continue;
        }
        for (dp, v) in &r.decision {
            if let Some((inv, iv)) = engine::invariant_value(spec, dp) {
                if v != iv {
                    d.push(Diagnostic::error(
                        Code::InvariantOverride,
                        &l.file,
                        format!(
                            "rule `{id}` sets `{dp}` = {} but invariant `{}` fixes it to {}",
                            engine::show(v),
                            inv.id,
                            engine::show(iv)
                        ),
                    ));
                } else {
                    d.push(Diagnostic::warning(
                        Code::Redundant,
                        &l.file,
                        format!("rule `{id}` repeats invariant `{}` on `{dp}`", inv.id),
                    ));
                }
            }
        }
    }
}

fn check_transitions(spec: &Spec, d: &mut Vec<Diagnostic>) {
    for (id, l) in &spec.transitions {
        let t = &l.item;
        let f = &l.file;
        let mut ok = true;
        for c in [&t.from, &t.to] {
            if !spec.contexts.contains_key(c) {
                d.push(Diagnostic::error(
                    Code::Dangling,
                    f,
                    format!("transition `{id}` names unknown context `{c}`"),
                ));
                ok = false;
            }
        }
        if !ok || t.forbidden {
            continue;
        }
        for dp in t.carries.iter().filter(|dp| t.changes.contains(dp)) {
            d.push(Diagnostic::error(
                Code::Transition,
                f,
                format!("transition `{id}` both carries and changes `{dp}`"),
            ));
        }
        let all = engine::all_decision_points(spec);
        let relevant: BTreeSet<&String> = all
            .iter()
            .filter(|dp| {
                !engine::candidates(spec, &t.from, dp).is_empty()
                    || !engine::candidates(spec, &t.to, dp).is_empty()
            })
            .collect();
        for dp in relevant {
            let before = engine::resolve(spec, &t.from, dp);
            let after = engine::resolve(spec, &t.to, dp);
            let (vb, va) = match (&before, &after) {
                (Resolution::Decided { value: a, .. }, Resolution::Decided { value: b, .. }) => {
                    (Some(*a), Some(*b))
                }
                (Resolution::Decided { value, .. }, _) => (Some(*value), None),
                (_, Resolution::Decided { value, .. }) => (None, Some(*value)),
                _ => (None, None),
            };
            let carried = t.carries.contains(dp);
            let changed = t.changes.contains(dp);
            if carried {
                if vb != va {
                    d.push(Diagnostic::error(
                        Code::Transition,
                        f,
                        format!(
                            "transition `{id}` carries `{dp}` but it is {} in `{}` and {} in `{}`",
                            vb.map(engine::show).unwrap_or("unset".into()),
                            t.from,
                            va.map(engine::show).unwrap_or("unset".into()),
                            t.to
                        ),
                    ));
                }
            } else if changed {
                if let Some((inv, _)) = engine::invariant_value(spec, dp) {
                    d.push(Diagnostic::error(
                        Code::Transition,
                        f,
                        format!(
                            "transition `{id}` changes `{dp}`, which invariant `{}` fixes",
                            inv.id
                        ),
                    ));
                } else if vb == va {
                    d.push(Diagnostic::warning(
                        Code::Transition,
                        f,
                        format!("transition `{id}` says `{dp}` changes but it resolves the same in both contexts"),
                    ));
                }
            } else {
                d.push(Diagnostic::error(
                    Code::Transition,
                    f,
                    format!(
                        "transition `{id}` does not say whether `{dp}` carries over or changes"
                    ),
                ));
            }
        }
        for dp in t.carries.iter().chain(&t.changes) {
            if !all.contains(dp) {
                d.push(Diagnostic::warning(
                    Code::Unused,
                    f,
                    format!("transition `{id}` lists `{dp}`, which no rule sets"),
                ));
            }
        }
    }
}

fn check_feature_refs(spec: &Spec, d: &mut Vec<Diagnostic>) {
    for (id, l) in &spec.features {
        for c in &l.item.contexts {
            if !spec.contexts.contains_key(c) {
                d.push(Diagnostic::error(
                    Code::Dangling,
                    &l.file,
                    format!("feature `{id}` names unknown context `{c}`"),
                ));
            }
        }
        for r in &l.item.rules {
            if !spec.rules.contains_key(r) {
                d.push(Diagnostic::error(
                    Code::Dangling,
                    &l.file,
                    format!("feature `{id}` cites unknown rule `{r}`"),
                ));
            }
        }
    }
}

/// One cell of a feature's coverage matrix.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Cell {
    pub context: String,
    pub decision_point: String,
    /// `decided`, `gap` or `conflict`.
    pub state: &'static str,
    pub value: Option<serde_json::Value>,
    pub rules: Vec<String>,
}

/// The feature gate: everything `check_spec` finds that touches the
/// feature, plus gaps, unapproved and uncited rules, and open questions.
pub fn check_feature(spec: &Spec, feat_id: &str) -> (Vec<Diagnostic>, Vec<Cell>) {
    let mut d = Vec::new();
    let Some(l) = spec.features.get(feat_id) else {
        d.push(Diagnostic::error(
            Code::Dangling,
            spec.root.display().to_string(),
            format!("unknown feature `{feat_id}`"),
        ));
        return (d, vec![]);
    };
    let f: &Feature = &l.item;
    let file = &l.file;

    for q in &f.open_questions {
        d.push(Diagnostic::error(
            Code::OpenQuestion,
            file,
            format!("open question: {q}"),
        ));
    }

    let mut cells = Vec::new();
    let mut governing: BTreeSet<String> = BTreeSet::new();
    for ctx in f.contexts.iter().filter(|c| spec.contexts.contains_key(*c)) {
        for dp in &f.decision_points {
            match engine::resolve(spec, ctx, dp) {
                Resolution::Gap => {
                    d.push(Diagnostic::error(
                        Code::Gap,
                        file,
                        format!("no rule decides `{dp}` in context `{ctx}`"),
                    ));
                    cells.push(Cell {
                        context: ctx.clone(),
                        decision_point: dp.clone(),
                        state: "gap",
                        value: None,
                        rules: vec![],
                    });
                }
                Resolution::Conflict { rules } => {
                    let ids: Vec<String> = rules.iter().map(|r| r.id.clone()).collect();
                    d.push(Diagnostic::error(
                        Code::Conflict,
                        file,
                        format!(
                            "`{dp}` in context `{ctx}` is contested by {}",
                            ids.join(", ")
                        ),
                    ));
                    cells.push(Cell {
                        context: ctx.clone(),
                        decision_point: dp.clone(),
                        state: "conflict",
                        value: None,
                        rules: ids,
                    });
                }
                Resolution::Decided { value, rules, .. } => {
                    let ids: Vec<String> = rules.iter().map(|r| r.id.clone()).collect();
                    governing.extend(ids.iter().cloned());
                    cells.push(Cell {
                        context: ctx.clone(),
                        decision_point: dp.clone(),
                        state: "decided",
                        value: Some(value.clone()),
                        rules: ids,
                    });
                }
            }
        }
    }

    for rid in &governing {
        let r = &spec.rules[rid].item;
        if r.status != RuleStatus::Approved {
            d.push(Diagnostic::error(
                Code::Unapproved,
                file,
                format!("governing rule `{rid}` is not approved"),
            ));
        }
        if !f.rules.contains(rid) {
            d.push(Diagnostic::error(
                Code::Uncited,
                file,
                format!("rule `{rid}` governs this feature but is not listed in `rules`"),
            ));
        }
    }
    for rid in &f.rules {
        let Some(rl) = spec.rules.get(rid) else {
            continue;
        };
        if !governing.contains(rid) {
            if rl.item.status != RuleStatus::Approved {
                d.push(Diagnostic::error(
                    Code::Unapproved,
                    file,
                    format!("cited rule `{rid}` is not approved"),
                ));
            }
            d.push(Diagnostic::warning(
                Code::Unused,
                file,
                format!("cited rule `{rid}` governs none of this feature's contexts and decision points"),
            ));
        }
    }

    // Whole-spec problems that involve this feature's contexts or rules.
    let touches: BTreeSet<&str> = f
        .rules
        .iter()
        .chain(governing.iter())
        .map(|s| s.as_str())
        .collect();
    for diag in check_spec(spec) {
        let mentions_feature = diag.file == *file
            || touches
                .iter()
                .any(|r| diag.message.contains(&format!("`{r}`")))
            || f.contexts
                .iter()
                .any(|c| diag.message.contains(&format!("`{c}`")));
        if mentions_feature && !d.iter().any(|x| x.message == diag.message) {
            d.push(diag);
        }
    }
    (d, cells)
}

/// Renders a coverage matrix: contexts as rows, decision points as columns.
pub fn render_matrix(f: &Feature, cells: &[Cell]) -> String {
    let mut out = String::new();
    let w0 = f.contexts.iter().map(|c| c.len()).max().unwrap_or(7).max(7);
    let cell_text = |c: &Cell| match c.state {
        "decided" => format!(
            "{} ({})",
            engine::show(c.value.as_ref().unwrap()),
            c.rules.join(",")
        ),
        "gap" => "GAP".to_string(),
        _ => format!("CONFLICT ({})", c.rules.join(",")),
    };
    let widths: Vec<usize> = f
        .decision_points
        .iter()
        .map(|dp| {
            cells
                .iter()
                .filter(|c| &c.decision_point == dp)
                .map(|c| cell_text(c).len())
                .chain([dp.len()])
                .max()
                .unwrap()
        })
        .collect();
    out.push_str(&format!("{:w0$}", "context"));
    for (dp, w) in f.decision_points.iter().zip(&widths) {
        out.push_str(&format!(" | {dp:w$}"));
    }
    out.push('\n');
    for ctx in &f.contexts {
        out.push_str(&format!("{ctx:w0$}"));
        for (dp, w) in f.decision_points.iter().zip(&widths) {
            let t = cells
                .iter()
                .find(|c| &c.context == ctx && &c.decision_point == dp)
                .map(cell_text)
                .unwrap_or_else(|| "?".into());
            out.push_str(&format!(" | {t:w$}"));
        }
        out.push('\n');
    }
    out
}
