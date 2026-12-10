//! Transportive AI context engine.
//!
//! Loads a business-rule spec, rejects missing or conflicting rules, and
//! resolves the exact rules a coding agent must implement for a feature.

pub mod check;
pub mod diag;
pub mod engine;
pub mod load;
pub mod model;
pub mod pack;
