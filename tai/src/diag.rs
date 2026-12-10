use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// Stable diagnostic codes. Hooks and CI may match on them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Code {
    /// File cannot be read or does not match the schema.
    Schema,
    DuplicateId,
    /// A reference to a context, rule or feature that does not exist.
    Dangling,
    Cycle,
    NoExample,
    /// Two rules set different values on one decision point in one context.
    Conflict,
    /// A contextual rule contradicts an invariant.
    InvariantOverride,
    /// A feature's context and decision point has no governing rule.
    Gap,
    Transition,
    /// A feature relies on a rule that is not approved.
    Unapproved,
    /// A governing rule is missing from the feature's `rules` list.
    Uncited,
    OpenQuestion,
    Approval,
    Redundant,
    Unused,
    /// A feature's latest trace no longer matches its rules (`tai check`).
    Stale,
    /// The same, as an error (`tai trace verify`).
    StaleError,
    /// An `@rule` tag names a rule the spec does not define (warning).
    UnknownTag,
    /// The same, as an error (`tai trace verify`).
    UnknownTagError,
    /// A changed file with `@rule` tags has no trace recorded for its rules.
    Untraced,
    /// A trace file cannot be read.
    Trace,
    /// A feature's latest trace records failing tests or verdicts.
    TraceFailing,
}

impl Serialize for Code {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Code::Schema => "E-SCHEMA",
            Code::DuplicateId => "E-DUP-ID",
            Code::Dangling => "E-DANGLING",
            Code::Cycle => "E-CYCLE",
            Code::NoExample => "E-NO-EXAMPLE",
            Code::Conflict => "E-CONFLICT",
            Code::InvariantOverride => "E-INVARIANT-OVERRIDE",
            Code::Gap => "E-GAP",
            Code::Transition => "E-TRANSITION",
            Code::Unapproved => "E-UNAPPROVED",
            Code::Uncited => "E-UNCITED",
            Code::OpenQuestion => "E-OPEN-QUESTION",
            Code::Approval => "E-APPROVAL",
            Code::Redundant => "W-REDUNDANT",
            Code::Unused => "W-UNUSED",
            Code::Stale => "W-STALE",
            Code::StaleError => "E-STALE",
            Code::UnknownTag => "W-UNKNOWN-TAG",
            Code::UnknownTagError => "E-UNKNOWN-TAG",
            Code::Untraced => "E-UNTRACED",
            Code::Trace => "E-TRACE",
            Code::TraceFailing => "W-TRACE-FAILING",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: Code,
    pub file: String,
    pub message: String,
}

impl Diagnostic {
    pub fn error(code: Code, file: impl Into<String>, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Error,
            code,
            file: file.into(),
            message: message.into(),
        }
    }
    pub fn warning(code: Code, file: impl Into<String>, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            code,
            file: file.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sev = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(
            f,
            "{sev}[{}] {}: {}",
            self.code.as_str(),
            self.file,
            self.message
        )
    }
}

pub fn has_errors(diags: &[Diagnostic]) -> bool {
    diags.iter().any(|d| d.severity == Severity::Error)
}
