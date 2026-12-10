use clap::{Parser, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tai::{check, diag, load, model, pack};

/// Transportive AI context engine.
///
/// Exit codes: 0 = no errors, 1 = the spec has errors, 2 = usage or I/O error.
#[derive(Parser)]
#[command(name = "tai", version)]
struct Cli {
    /// Path to the spec directory.
    #[arg(long, global = true, default_value = "spec")]
    spec: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Check the whole spec, or gate one feature with --feature.
    Check {
        /// Feature id to gate before coding (adds gap, approval and coverage checks).
        #[arg(long)]
        feature: Option<String>,
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
        /// Treat warnings as errors.
        #[arg(long)]
        strict: bool,
    },
    /// Write the context pack for a feature (fails if the feature check fails).
    Resolve {
        feature: String,
        #[arg(long, value_enum, default_value_t = PackFormat::Markdown)]
        format: PackFormat,
        /// Write to this file instead of stdout.
        #[arg(long, short)]
        out: Option<PathBuf>,
    },
    /// Write the JSON Schemas for the spec files (for editor autocomplete).
    Schema {
        /// Output directory.
        #[arg(long, default_value = "schema")]
        out: PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
}

#[derive(Clone, Copy, ValueEnum)]
enum PackFormat {
    Markdown,
    Json,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Check {
            feature,
            format,
            strict,
        } => run_check(&cli.spec, feature, format, strict),
        Cmd::Resolve {
            feature,
            format,
            out,
        } => run_resolve(&cli.spec, &feature, format, out),
        Cmd::Schema { out } => run_schema(&out),
    }
}

fn run_check(root: &Path, feature: Option<String>, format: Format, strict: bool) -> ExitCode {
    let (spec, mut diags) = load::load(root);
    let mut cells = vec![];
    match &feature {
        Some(f) => {
            let (d, c) = check::check_feature(&spec, f);
            diags.extend(d);
            cells = c;
        }
        None => diags.extend(check::check_spec(&spec)),
    }
    diags.sort_by(|a, b| (a.severity, &a.file).cmp(&(b.severity, &b.file)));
    let failed = diag::has_errors(&diags) || (strict && !diags.is_empty());

    match format {
        Format::Json => {
            let out = serde_json::json!({
                "ok": !failed,
                "spec_hash": spec.hash,
                "feature": feature,
                "diagnostics": diags,
                "coverage": cells,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
        }
        Format::Text => {
            if let Some(fid) = &feature {
                if let Some(f) = spec.features.get(fid) {
                    println!("Coverage for {fid}:\n");
                    println!("{}", check::render_matrix(&f.item, &cells));
                }
            }
            for d in &diags {
                eprintln!("{d}");
            }
            let errors = diags
                .iter()
                .filter(|d| d.severity == diag::Severity::Error)
                .count();
            let warnings = diags.len() - errors;
            let what = feature
                .as_deref()
                .map(|f| format!("feature {f}"))
                .unwrap_or("spec".into());
            if failed {
                eprintln!("\n{what}: FAILED ({errors} error(s), {warnings} warning(s))");
            } else {
                println!("{what}: OK ({warnings} warning(s))");
            }
        }
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn run_resolve(root: &Path, feature: &str, format: PackFormat, out: Option<PathBuf>) -> ExitCode {
    let (spec, mut diags) = load::load(root);
    diags.extend(check::check_feature(&spec, feature).0);
    if diag::has_errors(&diags) {
        for d in diags.iter().filter(|d| d.severity == diag::Severity::Error) {
            eprintln!("{d}");
        }
        eprintln!("\nrefusing to resolve {feature}: run `tai check --feature {feature}` and fix the errors");
        return ExitCode::from(1);
    }
    let p = pack::build(&spec, feature).expect("feature exists after a clean check");
    let text = match format {
        PackFormat::Markdown => pack::to_markdown(&p),
        PackFormat::Json => serde_json::to_string_pretty(&p).unwrap() + "\n",
    };
    match out {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("cannot write {}: {e}", path.display());
                return ExitCode::from(2);
            }
        }
        None => print!("{text}"),
    }
    ExitCode::SUCCESS
}

fn run_schema(out: &Path) -> ExitCode {
    let schemas = [
        ("tai.schema.json", schemars::schema_for!(model::Config)),
        (
            "contexts.schema.json",
            schemars::schema_for!(model::ContextsFile),
        ),
        ("rules.schema.json", schemars::schema_for!(model::RulesFile)),
        (
            "transitions.schema.json",
            schemars::schema_for!(model::TransitionsFile),
        ),
        (
            "feature.schema.json",
            schemars::schema_for!(model::FeatureFile),
        ),
    ];
    if let Err(e) = std::fs::create_dir_all(out) {
        eprintln!("cannot create {}: {e}", out.display());
        return ExitCode::from(2);
    }
    for (name, schema) in schemas {
        let path = out.join(name);
        let text = serde_json::to_string_pretty(&schema).unwrap() + "\n";
        if let Err(e) = std::fs::write(&path, text) {
            eprintln!("cannot write {}: {e}", path.display());
            return ExitCode::from(2);
        }
        println!("wrote {}", path.display());
    }
    ExitCode::SUCCESS
}
