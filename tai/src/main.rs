use clap::{Parser, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tai::{approve, check, diag, hook, load, model, pack, session, testgen, testrun};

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
    /// Generate the feature's tests from the spec: Gherkin scenarios from the
    /// rules' examples, plus runner files (step definitions, property tests for
    /// invariants). Fails if the feature check fails.
    GenTests {
        feature: String,
        /// Runner to generate for (default: `tests.runner` in spec/tai.yaml, else cucumber-js).
        #[arg(long, value_enum)]
        runner: Option<model::Runner>,
        /// Write nothing; exit 1 if the files on disk differ from what would be generated.
        #[arg(long)]
        check: bool,
        /// Also write a starting tests/tai-adapter.ts if it does not exist (cucumber-js runner).
        #[arg(long)]
        init_adapter: bool,
    },
    /// Check the generated tests are current, then run `tests.commands` from
    /// spec/tai.yaml in the project directory. Defaults to the active feature.
    Test { feature: Option<String> },
    /// Gate a feature and make it the active one: writes .tai/context/<FEATURE>.md
    /// and .tai/active.json, and regenerates its tests if `tests:` is configured.
    /// Business code may only be edited while a feature is active.
    Start { feature: String },
    /// Clear the active feature.
    Stop,
    /// Show the active feature and whether its check is still green.
    Status,
    /// Approve a rule: sets `status: approved` and adds the approver. For humans.
    Approve {
        rule: String,
        /// Who approves (must be allowed by the domain's approval policy).
        #[arg(long)]
        by: String,
    },
    /// Claude Code hook handlers: read the hook event JSON on stdin.
    Hook {
        #[arg(value_enum)]
        event: HookEvent,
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
enum HookEvent {
    PreToolUse,
    Stop,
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
        Cmd::GenTests {
            feature,
            runner,
            check,
            init_adapter,
        } => run_gen_tests(&cli.spec, &feature, runner, check, init_adapter),
        Cmd::Test { feature } => run_test(&cli.spec, feature),
        Cmd::Start { feature } => run_start(&cli.spec, &feature),
        Cmd::Stop => run_stop(&cli.spec),
        Cmd::Status => run_status(&cli.spec),
        Cmd::Approve { rule, by } => run_approve(&cli.spec, &rule, &by),
        Cmd::Hook { event } => run_hook(&cli.spec, event),
        Cmd::Schema { out } => run_schema(&out),
    }
}

fn print_diags<'a>(diags: impl IntoIterator<Item = &'a diag::Diagnostic>) {
    for d in diags {
        eprintln!("{d}");
    }
}

fn run_start(spec_dir: &Path, feature: &str) -> ExitCode {
    match session::start(spec_dir, feature) {
        Ok(session::Started::Ok {
            active,
            pack_path,
            generated,
            spec,
            diags,
            cells,
        }) => {
            if let Some(f) = spec.features.get(feature) {
                println!("Coverage for {feature}:\n");
                println!("{}", check::render_matrix(&f.item, &cells));
            }
            print_diags(&diags);
            println!(
                "started {}: context pack in {}",
                active.feature,
                pack_path.display()
            );
            for p in &generated {
                println!("generated {}", p.display());
            }
            if spec.config.tests.is_some() {
                println!(
                    "Generated tests are locked: implement until `tai test {}` passes, writing only {} on the test side.",
                    active.feature,
                    testgen::ADAPTER_PATH
                );
            }
            println!("Implement only the rules in the context pack; tag code with `@rule <ID>`.");
            ExitCode::SUCCESS
        }
        Ok(session::Started::Failed { diags, .. }) => {
            print_diags(
                &session::errors(&diags)
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            eprintln!("\nrefusing to start {feature}: `tai check --feature {feature}` fails");
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("cannot start {feature}: {e}");
            ExitCode::from(2)
        }
    }
}

/// The feature gate for commands that refuse a failing feature.
fn gated(spec_dir: &Path, feature: &str, what: &str) -> Option<load::Spec> {
    let (spec, diags, _) = session::gate(spec_dir, feature);
    if diag::has_errors(&diags) {
        print_diags(session::errors(&diags));
        eprintln!(
            "\nrefusing to {what} {feature}: run `tai check --feature {feature}` and fix the errors"
        );
        return None;
    }
    Some(spec)
}

fn run_gen_tests(
    spec_dir: &Path,
    feature: &str,
    runner: Option<model::Runner>,
    check_only: bool,
    init_adapter: bool,
) -> ExitCode {
    let Some(spec) = gated(spec_dir, feature, "generate tests for") else {
        return ExitCode::from(1);
    };
    let runner = runner.unwrap_or_else(|| testgen::configured_runner(&spec));
    let files = match testgen::generate(&spec, feature, runner) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
    };
    let root = session::project_root(spec_dir);
    if check_only {
        let stale = testgen::drift(&root, &files);
        if stale.is_empty() {
            println!("generated tests for {feature} are up to date");
            return ExitCode::SUCCESS;
        }
        for s in &stale {
            eprintln!("{s}");
        }
        eprintln!("\ngenerated tests for {feature} are out of date: run `tai gen-tests {feature}` and commit the result");
        return ExitCode::from(1);
    }
    match testgen::write(&root, &files) {
        Ok(written) => {
            for f in &files {
                let state = if written.contains(&f.path) {
                    "wrote"
                } else {
                    "unchanged"
                };
                println!("{state} {}", f.path.display());
            }
        }
        Err(e) => {
            eprintln!("cannot write generated tests: {e}");
            return ExitCode::from(2);
        }
    }
    if init_adapter && runner == model::Runner::CucumberJs {
        let path = root.join(testgen::ADAPTER_PATH);
        if path.exists() {
            println!(
                "kept {} (it exists; it is yours to edit)",
                testgen::ADAPTER_PATH
            );
        } else {
            let text = testgen::adapter_template(&spec, feature);
            if let Err(e) = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| std::fs::write(&path, text))
            {
                eprintln!("cannot write {}: {e}", path.display());
                return ExitCode::from(2);
            }
            println!(
                "wrote {} (template: map the steps onto your code)",
                testgen::ADAPTER_PATH
            );
        }
    }
    ExitCode::SUCCESS
}

fn run_test(spec_dir: &Path, feature: Option<String>) -> ExitCode {
    let root = session::project_root(spec_dir);
    let Some(feature) = feature.or_else(|| session::read_active(&root).map(|a| a.feature)) else {
        eprintln!("no feature given and no active feature: run `tai test <FEATURE>`");
        return ExitCode::from(2);
    };
    let Some(spec) = gated(spec_dir, &feature, "test") else {
        return ExitCode::from(1);
    };
    match testrun::run(&spec, spec_dir, &feature, false) {
        testrun::Outcome::NotConfigured => {
            println!(
                "no `tests:` in {}: nothing to run",
                spec_dir.join("tai.yaml").display()
            );
            ExitCode::SUCCESS
        }
        testrun::Outcome::Passed => {
            println!("tests for {feature}: OK");
            ExitCode::SUCCESS
        }
        testrun::Outcome::Stale(files) => {
            for f in &files {
                eprintln!("{f}");
            }
            eprintln!(
                "\ngenerated tests for {feature} are out of date: run `tai gen-tests {feature}`"
            );
            ExitCode::from(1)
        }
        testrun::Outcome::Failed {
            command, status, ..
        } => {
            eprintln!("\ntests for {feature}: FAILED: `{command}` ({status})");
            ExitCode::from(1)
        }
    }
}

fn run_stop(spec_dir: &Path) -> ExitCode {
    match session::clear_active(&session::project_root(spec_dir)) {
        Ok(Some(a)) => println!("stopped {}", a.feature),
        Ok(None) => println!("no active feature"),
        Err(e) => {
            eprintln!("cannot clear the active feature: {e}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

fn run_status(spec_dir: &Path) -> ExitCode {
    let root = session::project_root(spec_dir);
    let Some(a) = session::read_active(&root) else {
        println!("no active feature (business code is locked; run `tai start <FEATURE>`)");
        return ExitCode::SUCCESS;
    };
    let (spec, diags, _) = session::gate(spec_dir, &a.feature);
    let errors = session::errors(&diags).len();
    println!("active feature: {} (since {})", a.feature, a.started_at);
    println!(
        "context pack:   {}",
        session::context_path(&root, &a.feature).display()
    );
    println!(
        "feature check:  {}",
        if errors == 0 {
            "OK".to_string()
        } else {
            format!("FAILED ({errors} error(s))")
        }
    );
    println!(
        "spec:           {}",
        if spec.hash == a.spec_hash {
            "unchanged since start".to_string()
        } else {
            format!("changed since start: run `tai start {}` again", a.feature)
        }
    );
    ExitCode::SUCCESS
}

fn run_approve(spec_dir: &Path, rule: &str, by: &str) -> ExitCode {
    match approve::approve(spec_dir, rule, by) {
        Ok(a) => {
            let what = if a.unchanged {
                "already approved"
            } else {
                "approved"
            };
            println!(
                "{rule} {what} by {} in {} ({} of {} required approver(s))",
                a.approvers.join(", "),
                a.file.display(),
                a.approvers.len(),
                a.required
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

/// Hook handler. Prints the decision as JSON on stdout and exits 0; with no
/// spec directory it prints nothing (allow). Unreadable input fails closed.
fn run_hook(spec: &Path, event: HookEvent) -> ExitCode {
    let mut raw = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut raw);
    let parsed = serde_json::from_str::<hook::HookInput>(&raw);
    let input = parsed.as_ref().ok();
    let spec_dir = if spec.is_absolute() {
        spec.to_path_buf()
    } else {
        let base = std::env::var_os("CLAUDE_PROJECT_DIR")
            .map(PathBuf::from)
            .or_else(|| input.and_then(|i| i.cwd.as_ref()).map(PathBuf::from))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        base.join(spec)
    };
    let Some(guard) = hook::Guard::new(&spec_dir) else {
        return ExitCode::SUCCESS;
    };
    let Ok(input) = parsed else {
        eprintln!("tai hook: cannot read the hook input as JSON; blocking to be safe");
        return ExitCode::from(2);
    };
    let out = match event {
        HookEvent::PreToolUse => {
            let (decision, reason) = match hook::pre_tool_use(&guard, &input) {
                hook::Decision::Allow(None) => return ExitCode::SUCCESS,
                hook::Decision::Allow(Some(note)) => {
                    let out = serde_json::json!({
                        "hookSpecificOutput": {
                            "hookEventName": "PreToolUse",
                            "additionalContext": note,
                        }
                    });
                    println!("{out}");
                    return ExitCode::SUCCESS;
                }
                hook::Decision::Deny(r) => ("deny", r),
                hook::Decision::Ask(r) => ("ask", r),
            };
            serde_json::json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": decision,
                    "permissionDecisionReason": reason,
                }
            })
        }
        HookEvent::Stop => match hook::stop(&guard, &input) {
            hook::StopDecision::Allow => return ExitCode::SUCCESS,
            hook::StopDecision::Block(reason) => {
                serde_json::json!({ "decision": "block", "reason": reason })
            }
        },
    };
    println!("{out}");
    ExitCode::SUCCESS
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
