//! The development tasks of mothtrap-cli.
//!
//! - `cargo xtask skills` writes the `skills/` folder from the templates in
//!   `skills-src/` and the command registry (section 4.2 of docs/PLAN.md).
//! - `cargo xtask skills --check` runs the four skill checks of CI (section
//!   4.3): drift, format, commands and secrets. It writes nothing.
//! - `cargo xtask eval [--model <ID>]` runs the LLM eval of the skills
//!   (section 4.4). With no `ANTHROPIC_API_KEY`, it skips and exits 0.

mod check;
mod eval;
mod generate;
mod shell;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "Usage: cargo xtask skills [--check]\n       cargo xtask eval [--model <ID>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = workspace_root();
    match args.as_slice() {
        ["skills"] => write_skills(&root),
        ["skills", "--check"] => check_skills(&root),
        ["eval", rest @ ..] => run_eval(&root, rest),
        _ => {
            print_err(USAGE);
            ExitCode::from(2)
        }
    }
}

/// The folder of the root Cargo.toml.
fn workspace_root() -> PathBuf {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    xtask.parent().unwrap_or(xtask).to_path_buf()
}

fn write_skills(root: &Path) -> ExitCode {
    let result =
        generate::generate(&root.join(generate::SOURCE_DIR), mothtrap_cli::skills::VERSION).and_then(|files| {
            generate::write(&root.join(generate::OUTPUT_DIR), &files)?;
            Ok(files.len())
        });
    match result {
        Ok(count) => {
            print_out(&format!("Wrote {count} files to {}/.", generate::OUTPUT_DIR));
            ExitCode::SUCCESS
        }
        Err(error) => {
            print_err(&format!("error: {error}"));
            ExitCode::FAILURE
        }
    }
}

fn check_skills(root: &Path) -> ExitCode {
    let version = mothtrap_cli::skills::VERSION;
    let expected = match generate::generate(&root.join(generate::SOURCE_DIR), version) {
        Ok(files) => files,
        Err(error) => {
            print_err(&format!("error: {error}"));
            return ExitCode::FAILURE;
        }
    };
    let actual = match check::read_tree(&root.join(generate::OUTPUT_DIR)) {
        Ok(files) => files,
        Err(error) => {
            print_err(&format!("error: {error}"));
            return ExitCode::FAILURE;
        }
    };

    let results = [
        ("drift", check::drift(&expected, &actual)),
        ("format", check::format(&actual, version)),
        ("commands", check::commands(&actual)),
        ("secrets", check::secrets(&actual)),
    ];
    let mut failed = false;
    for (name, problems) in &results {
        if problems.is_empty() {
            print_out(&format!("ok    {name}"));
        } else {
            failed = true;
            print_out(&format!("fail  {name}"));
            for problem in problems {
                print_out(&format!("      {problem}"));
            }
        }
    }
    if failed {
        print_err("The skill checks failed. If the drift check failed, run cargo xtask skills and commit skills/.");
        ExitCode::FAILURE
    } else {
        print_out(&format!("The skill checks passed for {} files.", actual.len()));
        ExitCode::SUCCESS
    }
}

fn run_eval(root: &Path, args: &[&str]) -> ExitCode {
    let env = |name: &str| std::env::var(name).ok().filter(|value| !value.trim().is_empty());
    match eval::run(root, args, &env, &mut |line| print_out(line)) {
        Ok(eval::Outcome::Skipped | eval::Outcome::Passed) => ExitCode::SUCCESS,
        Ok(eval::Outcome::Failed) => ExitCode::FAILURE,
        Err(error) if error.starts_with("unknown argument") || error.starts_with("--model") => {
            print_err(&format!("error: {error}"));
            print_err(eval::USAGE);
            ExitCode::from(2)
        }
        Err(error) => {
            print_err(&format!("error: {error}"));
            ExitCode::FAILURE
        }
    }
}

fn print_out(text: &str) {
    // A failed write to a closed pipe changes nothing. The exit code tells the result.
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn print_err(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}
