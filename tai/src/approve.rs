//! `tai approve`: the human's path to approving a rule.
//!
//! The rule's YAML block is edited in place (its `status` line and its
//! `approved_by` list), so comments and formatting elsewhere in the file
//! survive. The result is re-parsed and compared with the original before
//! it is written: if anything other than that rule's approval changed, or
//! the rule is written in a layout this editor does not handle (such as a
//! flow mapping `- { id: ... }`), nothing is written.

use crate::load;
use crate::model::{RuleStatus, RulesFile};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Approved {
    pub file: PathBuf,
    /// Approvers after the change, and how many the domain requires.
    pub approvers: Vec<String>,
    pub required: usize,
    /// The approver was already listed and the rule already approved.
    pub unchanged: bool,
}

pub fn approve(spec_dir: &Path, rule_id: &str, by: &str) -> Result<Approved, String> {
    let by = by.trim();
    if by.is_empty() {
        return Err("--by must name the approver".into());
    }
    let (spec, _) = load::load(spec_dir);
    let Some(located) = spec.rules.get(rule_id) else {
        return Err(format!(
            "unknown rule `{rule_id}` (or its file does not parse: run `tai check`)"
        ));
    };
    let rule = &located.item;
    let domain = spec.domain_of(rule);
    let cfg = &spec.config.approvers;
    let policy = cfg.domains.get(&domain).unwrap_or(&cfg.default);
    if !policy.people.is_empty() && !policy.people.iter().any(|p| p == by) {
        return Err(format!(
            "`{by}` is not an approver for domain `{domain}` (allowed: {})",
            policy.people.join(", ")
        ));
    }
    let mut approvers = rule.approved_by.clone();
    if !approvers.iter().any(|a| a == by) {
        approvers.push(by.to_string());
    }
    let file = spec_dir.parent().unwrap_or(spec_dir).join(&located.file);
    let unchanged = rule.status == RuleStatus::Approved && approvers == rule.approved_by;
    if unchanged {
        return Ok(Approved {
            file,
            approvers,
            required: policy.required,
            unchanged,
        });
    }

    let text =
        fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let new_text = edit_text(&text, rule_id, &approvers)?;
    verify(&text, &new_text, rule_id, &approvers)?;
    fs::write(&file, new_text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    Ok(Approved {
        file,
        approvers,
        required: policy.required,
        unchanged,
    })
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn is_content(line: &str) -> bool {
    let t = line.trim_start();
    !t.is_empty() && !t.starts_with('#')
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
        .unwrap_or(s)
}

/// Value of `key: value` on a line whose key starts at `col`, without any
/// trailing comment.
fn key_value<'a>(line: &'a str, col: usize, key: &str) -> Option<&'a str> {
    let rest = line.get(col..)?.strip_prefix(key)?.strip_prefix(':')?;
    let rest = match rest.find(" #") {
        Some(i) => &rest[..i],
        None => rest,
    };
    Some(rest.trim())
}

/// Rewrites the rule's block: `status: approved` and `approved_by`.
fn edit_text(text: &str, rule_id: &str, approvers: &[String]) -> Result<String, String> {
    let unsupported = || {
        format!("cannot edit rule `{rule_id}` in place (unusual layout): set `status: approved` and add the approver to `approved_by` by hand")
    };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();

    // The line holding `id: <rule_id>`, and the column of its keys.
    let (id_line, key_col) = lines
        .iter()
        .enumerate()
        .find_map(|(i, l)| {
            let t = l.trim_start();
            let (col, kv) = match t.strip_prefix("- ") {
                Some(rest) => (
                    indent(l) + 2 + (rest.len() - rest.trim_start().len()),
                    rest.trim_start(),
                ),
                None => (indent(l), t),
            };
            let v = kv.strip_prefix("id:")?;
            let v = match v.find(" #") {
                Some(i) => &v[..i],
                None => v,
            };
            (unquote(v) == rule_id).then_some((i, col))
        })
        .ok_or_else(unsupported)?;
    if key_col < 2 {
        return Err(unsupported());
    }
    let dash_col = key_col - 2;

    // The item starts at the line with the `- ` that opens this mapping.
    let start = (0..=id_line)
        .rev()
        .find(|&i| {
            let l = &lines[i];
            indent(l) == dash_col && l.trim_start().starts_with('-')
        })
        .ok_or_else(unsupported)?;
    let end = (start + 1..lines.len())
        .find(|&i| is_content(&lines[i]) && indent(&lines[i]) <= dash_col)
        .unwrap_or(lines.len());

    let field_line = |lines: &[String], key: &str| {
        (start..end).find(|&i| {
            let l = &lines[i];
            let at = if i == start { key_col } else { indent(l) };
            at == key_col && key_value(l, key_col, key).is_some()
        })
    };

    let pad = " ".repeat(key_col);
    let status = field_line(&lines, "status").ok_or_else(unsupported)?;
    let head = lines[status][..key_col].to_string();
    lines[status] = format!("{head}status: approved");

    let list = format!("approved_by: [{}]", approvers.join(", "));
    match field_line(&lines, "approved_by") {
        Some(i) => {
            let head = lines[i][..key_col].to_string();
            let value = key_value(&lines[i], key_col, "approved_by").unwrap_or("");
            if value.is_empty() {
                // Block list: drop its items, write the flow form instead.
                let mut j = i + 1;
                while j < end
                    && indent(&lines[j]) >= key_col
                    && lines[j].trim_start().starts_with("- ")
                {
                    j += 1;
                }
                lines.drain(i + 1..j);
            }
            lines[i] = format!("{head}{list}");
        }
        None => lines.insert(status + 1, format!("{pad}{list}")),
    }

    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// The edit must change nothing but this rule's status and approvers.
fn verify(old: &str, new: &str, rule_id: &str, approvers: &[String]) -> Result<(), String> {
    let fail = || {
        format!("in-place edit of rule `{rule_id}` did not verify; nothing written. Set `status: approved` and `approved_by` by hand")
    };
    let old_f: RulesFile = serde_norway::from_str(old).map_err(|_| fail())?;
    let new_f: RulesFile = serde_norway::from_str(new).map_err(|_| fail())?;
    let mut expected = serde_json::to_value(&old_f).map_err(|_| fail())?;
    for r in expected["rules"].as_array_mut().ok_or_else(fail)? {
        if r["id"] == rule_id {
            r["status"] = "approved".into();
            r["approved_by"] = serde_json::to_value(approvers).unwrap();
        }
    }
    let got = serde_json::to_value(&new_f).map_err(|_| fail())?;
    if got == expected {
        Ok(())
    } else {
        Err(fail())
    }
}
