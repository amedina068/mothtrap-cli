//! The skill generator (section 4.2 of docs/PLAN.md).
//!
//! The template `skills-src/<name>/body.md` and the command registry give
//! `skills/<name>/SKILL.md` and `skills/<name>/references/<file>.md`. A
//! person writes the template. The generator writes the other text.
//!
//! A template line can hold one marker:
//!
//! - `<!-- generated:exit-codes -->`: the exit code table.
//! - `<!-- generated:global-flags -->`: the table of the global flags.
//! - `<!-- generated:commands NAME [GROUP...] -->`: a table of the commands
//!   of each GROUP, and a link to `references/NAME.md`. A group is the first
//!   word of a command name. Without a GROUP, the group is NAME. The
//!   generator writes the reference file with the usage, the flags, the
//!   examples, the exit codes and the JSON `data` of each command.
//!
//! A skill can also have hand-written reference files in
//! `skills-src/<name>/references/<file>.md`. The generator writes each one
//! to `skills/<name>/references/<file>.md`. Such a file can hold the
//! `exit-codes` and `global-flags` markers, but not a `commands` marker. Its
//! name must not be the name of a generated reference file.
//!
//! `{{version}}` in a template is the CLI version. Each output file ends
//! with the marker line of `mothtrap_cli::skills::stamp`.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use mothtrap_cli::skills::stamp;
use serde_json::Value;

/// The folder of the templates.
pub const SOURCE_DIR: &str = "skills-src";
/// The folder of the generated skills. The binary embeds it.
pub const OUTPUT_DIR: &str = "skills";
/// The file name of a template.
const TEMPLATE: &str = "body.md";
/// The folder of the hand-written reference files of a skill.
const REFERENCES: &str = "references";

/// One generated file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// The path under `skills/` with `/`, for example `mothtrap/SKILL.md`.
    pub path: String,
    pub content: String,
}

/// The files of each skill in `source`, sorted by path.
pub fn generate(source: &Path, version: &str) -> Result<Vec<File>, String> {
    let registry = mothtrap_cli::registry::describe_all();
    let mut names = Vec::new();
    let entries = fs::read_dir(source).map_err(|error| format!("Cannot read {} ({error}).", source.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Cannot read {} ({error}).", source.display()))?;
        if entry.path().is_dir() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    if names.is_empty() {
        return Err(format!("{} has no skill folder.", source.display()));
    }

    let mut files = Vec::new();
    for name in names {
        let path = source.join(&name).join(TEMPLATE);
        let template =
            fs::read_to_string(&path).map_err(|error| format!("Cannot read {} ({error}).", path.display()))?;
        let rendered = render(&template, &registry, version).map_err(|error| format!("{}: {error}", path.display()))?;
        files.push(File {
            path: format!("{name}/SKILL.md"),
            content: stamp(&rendered.text, version),
        });
        for (file, groups) in &rendered.references {
            let text = reference(groups, &registry, version);
            files.push(File {
                path: format!("{name}/references/{file}.md"),
                content: stamp(&text, version),
            });
        }
        for (file, text) in hand_written(&source.join(&name).join(REFERENCES), &registry, version)? {
            if rendered.references.iter().any(|(generated, _)| *generated == file) {
                return Err(format!(
                    "{}: references/{file}.md comes two times. A generated reference file has this name.",
                    source.join(&name).join(REFERENCES).display()
                ));
            }
            files.push(File {
                path: format!("{name}/references/{file}.md"),
                content: stamp(&text, version),
            });
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// The hand-written reference files in `dir`, as their names with no `.md`
/// and their rendered text. A missing folder has no files.
fn hand_written(dir: &Path, registry: &Value, version: &str) -> Result<Vec<(String, String)>, String> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(dir).map_err(|error| format!("Cannot read {} ({error}).", dir.display()))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("Cannot read {} ({error}).", dir.display()))?;
        paths.push(entry.path());
    }
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        let markdown = path.extension().is_some_and(|ext| ext == "md");
        let valid_name = !stem.is_empty() && stem.chars().all(|c| c.is_ascii_lowercase() || c == '-');
        if !path.is_file() || !markdown || !valid_name {
            return Err(format!(
                "{}: a reference template is a file <name>.md, with a-z and - in the name.",
                path.display()
            ));
        }
        let template =
            fs::read_to_string(&path).map_err(|error| format!("Cannot read {} ({error}).", path.display()))?;
        let rendered = render(&template, registry, version).map_err(|error| format!("{}: {error}", path.display()))?;
        if !rendered.references.is_empty() {
            return Err(format!(
                "{}: a reference template cannot hold a commands marker. Put the marker in body.md.",
                path.display()
            ));
        }
        out.push((stem.to_owned(), rendered.text));
    }
    Ok(out)
}

/// Writes `files` to `dir`, and removes each other file in `dir`. Then the
/// folder holds exactly the generator output.
pub fn write(dir: &Path, files: &[File]) -> Result<(), String> {
    for old in crate::check::read_tree(dir)? {
        if !files.iter().any(|file| file.path == old.path) {
            let path = dir.join(&old.path);
            fs::remove_file(&path).map_err(|error| format!("Cannot remove {} ({error}).", path.display()))?;
        }
    }
    for file in files {
        let path = dir.join(&file.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("Cannot create {} ({error}).", parent.display()))?;
        }
        if fs::read_to_string(&path).ok().as_deref() != Some(file.content.as_str()) {
            fs::write(&path, &file.content).map_err(|error| format!("Cannot write {} ({error}).", path.display()))?;
        }
    }
    remove_empty_dirs(dir);
    Ok(())
}

fn remove_empty_dirs(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            remove_empty_dirs(&path);
            // remove_dir removes only an empty folder.
            let _ = fs::remove_dir(&path);
        }
    }
}

/// A rendered template: the text of `SKILL.md` and the reference files with
/// their groups.
struct Rendered {
    text: String,
    references: Vec<(String, Vec<String>)>,
}

fn render(template: &str, registry: &Value, version: &str) -> Result<Rendered, String> {
    let mut text = String::new();
    let mut references: Vec<(String, Vec<String>)> = Vec::new();
    for (index, line) in template.lines().enumerate() {
        let trimmed = line.trim();
        let Some(marker) = trimmed
            .strip_prefix("<!-- generated:")
            .and_then(|rest| rest.strip_suffix("-->"))
        else {
            text.push_str(&line.replace("{{version}}", version));
            text.push('\n');
            continue;
        };
        let words: Vec<&str> = marker.split_whitespace().collect();
        match words.as_slice() {
            ["exit-codes"] => text.push_str(&exit_codes(registry)),
            ["global-flags"] => text.push_str(&global_flags(registry)),
            ["commands", name, groups @ ..] => {
                let valid_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '-');
                if !valid_name {
                    return Err(format!("line {}: the reference name {name:?} is not valid.", index + 1));
                }
                if references.iter().any(|(file, _)| file == name) {
                    return Err(format!("line {}: the reference {name} comes two times.", index + 1));
                }
                let groups: Vec<String> = if groups.is_empty() {
                    vec![(*name).to_owned()]
                } else {
                    groups.iter().map(|group| (*group).to_owned()).collect()
                };
                for group in &groups {
                    if commands_of(registry, std::slice::from_ref(group)).is_empty() {
                        return Err(format!(
                            "line {}: the registry has no command in the group {group}.",
                            index + 1
                        ));
                    }
                }
                text.push_str(&command_table(name, &groups, registry));
                references.push(((*name).to_owned(), groups));
            }
            _ => return Err(format!("line {}: unknown marker {trimmed}", index + 1)),
        }
    }
    Ok(Rendered { text, references })
}

/// The commands of the groups, in the order of the registry.
fn commands_of<'a>(registry: &'a Value, groups: &[String]) -> Vec<&'a Value> {
    items(&registry["commands"])
        .iter()
        .filter(|command| {
            let first = text(&command["name"]).split(' ').next().unwrap_or_default();
            groups.iter().any(|group| group == first)
        })
        .collect()
}

fn exit_codes(registry: &Value) -> String {
    let mut out = String::from("| Code | Name | Meaning | Agent action |\n|---|---|---|---|\n");
    for row in items(&registry["exit_codes"]) {
        let _ = writeln!(
            out,
            "| {} | `{}` | {} | {} |",
            row["code"],
            text(&row["name"]),
            prose(text(&row["meaning"])),
            prose(text(&row["action"]))
        );
    }
    out
}

fn global_flags(registry: &Value) -> String {
    let mut out = String::from("| Flag | Help |\n|---|---|\n");
    for flag in items(&registry["global_flags"]) {
        let _ = writeln!(
            out,
            "| {} | {} |",
            flag_name(flag),
            prose(&sentence(text(&flag["help"])))
        );
    }
    out
}

fn command_table(name: &str, groups: &[String], registry: &Value) -> String {
    let mut out = String::from("| Command | Summary |\n|---|---|\n");
    for command in commands_of(registry, groups) {
        let _ = writeln!(
            out,
            "| `mothtrap {}` | {} |",
            text(&command["name"]),
            prose(&sentence(text(&command["summary"])))
        );
    }
    let _ = writeln!(
        out,
        "\nThe usage, the flags, the examples, the exit codes and the JSON `data` of each command are in [references/{name}.md](references/{name}.md)."
    );
    out
}

/// The text of one reference file.
fn reference(groups: &[String], registry: &Value, version: &str) -> String {
    let titles: Vec<String> = groups.iter().map(|group| format!("`mothtrap {group}`")).collect();
    let mut out = format!(
        "# Commands: {}\n\nThe facts of mothtrap-cli {version}. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.\n",
        titles.join(", ")
    );
    for command in commands_of(registry, groups) {
        let _ = write!(out, "\n## mothtrap {}\n\n", text(&command["name"]));
        out.push_str(&sentence(text(&command["summary"])).replace('<', "\\<"));
        out.push_str("\n\n");
        let _ = writeln!(out, "- Usage: `{}`", text(&command["usage"]));
        let endpoint = command["endpoint"].as_str().map_or_else(
            || "none. The command runs on this computer only.".to_owned(),
            |endpoint| endpoint.replace('<', "\\<"),
        );
        let _ = writeln!(out, "- API route: {endpoint}");
        let ability = command["ability"]
            .as_str()
            .map_or_else(|| "none".to_owned(), |ability| format!("`{ability}`"));
        let _ = writeln!(out, "- Token ability: {ability}");
        let _ = writeln!(out, "- Changes data: {}", yes_no(&command["writes"]));
        let _ = writeln!(
            out,
            "- Can stop so that a person acts (exit 15): {}",
            yes_no(&command["needs_person"])
        );
        let codes: Vec<String> = items(&command["exit_codes"])
            .iter()
            .map(|code| format!("`{code}`"))
            .collect();
        let _ = writeln!(out, "- Exit codes: {}", codes.join(", "));
        let _ = writeln!(out, "- JSON `data`: `{}`", text(&command["data"]));

        let arguments = items(&command["arguments"]);
        if !arguments.is_empty() {
            out.push_str("\nArguments:\n\n| Argument | Type | Required | Help |\n|---|---|---|---|\n");
            for argument in arguments {
                let _ = writeln!(
                    out,
                    "| `{}` | {} | {} | {} |",
                    code(text(&argument["name"])),
                    value_kind(argument),
                    yes_no(&argument["required"]),
                    prose(&sentence(text(&argument["help"])))
                );
            }
        }
        let flags = items(&command["flags"]);
        if !flags.is_empty() {
            out.push_str("\nFlags:\n\n| Flag | Value | Default | Help |\n|---|---|---|---|\n");
            for flag in flags {
                let _ = writeln!(
                    out,
                    "| {} | {} | {} | {} |",
                    flag_name(flag),
                    value_kind(flag),
                    default_of(flag),
                    prose(&sentence(text(&flag["help"])))
                );
            }
        }
        out.push_str("\nExamples:\n\n```sh\n");
        for example in items(&command["examples"]) {
            out.push_str(text(example));
            out.push('\n');
        }
        out.push_str("```\n");
    }
    out
}

/// `` `-n, --limit N` `` from a flag of the registry.
fn flag_name(flag: &Value) -> String {
    let mut names: Vec<&str> = Vec::new();
    if let Some(short) = flag["short"].as_str() {
        names.push(short);
    }
    if let Some(long) = flag["name"].as_str() {
        names.push(long);
    }
    let mut name = names.join(", ");
    if let Some(value) = flag["value_name"].as_str() {
        name.push(' ');
        name.push_str(value);
    }
    format!("`{}`", code(&name))
}

/// The value column of a flag or an argument.
fn value_kind(arg: &Value) -> String {
    let values: Vec<String> = items(&arg["values"])
        .iter()
        .map(|value| format!("`{}`", code(text(value))))
        .collect();
    match text(&arg["type"]) {
        "bool" => "none".to_owned(),
        "enum" => format!("one of {}", values.join(", ")),
        "list" => "a list".to_owned(),
        "count" => "a count".to_owned(),
        _ => "text".to_owned(),
    }
}

fn default_of(flag: &Value) -> String {
    match &flag["default"] {
        Value::Null => "none".to_owned(),
        Value::Bool(false) => "off".to_owned(),
        Value::String(value) => format!("`{}`", code(value)),
        other => format!("`{}`", code(&other.to_string())),
    }
}

/// The text with a period at the end. Clap removes the period of the first
/// line of a doc comment.
fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() || text.ends_with(['.', '!', '?', ':']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// Text for a Markdown table cell: one line, an escaped `|`, and an escaped
/// `<`, so a renderer does not read `<url>` as HTML.
fn prose(text: &str) -> String {
    text.replace('\n', " ").replace('|', "\\|").replace('<', "\\<")
}

/// Text for a code span in a table cell: one line and an escaped `|`.
fn code(text: &str) -> String {
    text.replace('\n', " ").replace('|', "\\|")
}

fn yes_no(value: &Value) -> &'static str {
    if *value == true { "yes" } else { "no" }
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE_TEXT: &str = "\
---
name: demo
description: A demo skill for the generator test.
metadata:
  author: mothtrap
  mothtrap-cli-version: {{version}}
---

# Demo

<!-- generated:commands releases -->

<!-- generated:exit-codes -->
";

    fn source_with(template: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temp dir");
        let skill = dir.path().join("demo");
        fs::create_dir(&skill).expect("the skill folder");
        fs::write(skill.join(TEMPLATE), template).expect("the template");
        dir
    }

    #[test]
    fn the_generator_output_matches_the_snapshot() {
        let source = source_with(TEMPLATE_TEXT);

        let files = generate(source.path(), "9.9.9").expect("the output");

        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["demo/SKILL.md", "demo/references/releases.md"]);
        let joined: Vec<String> = files
            .iter()
            .map(|file| format!("===== {} =====\n{}", file.path, file.content))
            .collect();
        insta::assert_snapshot!(joined.join("\n"));
    }

    #[test]
    fn a_hand_written_reference_gets_the_version_the_markers_and_the_marker_line() {
        let source = source_with(TEMPLATE_TEXT);
        let references = source.path().join("demo").join(REFERENCES);
        fs::create_dir(&references).expect("the references folder");
        fs::write(
            references.join("setup.md"),
            "# Setup of {{version}}\n\n<!-- generated:global-flags -->\n",
        )
        .expect("a reference template");

        let files = generate(source.path(), "9.9.9").expect("the output");

        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "demo/SKILL.md",
                "demo/references/releases.md",
                "demo/references/setup.md"
            ]
        );
        let setup = &files[2].content;
        assert!(setup.starts_with("# Setup of 9.9.9\n"), "{setup}");
        assert!(setup.contains("| Flag | Help |"), "{setup}");
        let found = mothtrap_cli::skills::marker(setup).expect("a marker line");
        assert!(found.intact, "the hash covers the text");
    }

    #[test]
    fn a_hand_written_reference_cannot_hold_a_commands_marker() {
        let source = source_with(TEMPLATE_TEXT);
        let references = source.path().join("demo").join(REFERENCES);
        fs::create_dir(&references).expect("the references folder");
        fs::write(
            references.join("more.md"),
            "# More\n<!-- generated:commands issues -->\n",
        )
        .expect("a reference template");

        let error = generate(source.path(), "9.9.9").expect_err("a commands marker");

        assert!(error.contains("more.md"), "{error}");
        assert!(error.contains("commands marker"), "{error}");
    }

    #[test]
    fn a_hand_written_reference_cannot_take_the_name_of_a_generated_one() {
        let source = source_with(TEMPLATE_TEXT);
        let references = source.path().join("demo").join(REFERENCES);
        fs::create_dir(&references).expect("the references folder");
        fs::write(references.join("releases.md"), "# Releases\n").expect("a reference template");

        let error = generate(source.path(), "9.9.9").expect_err("a name clash");

        assert!(error.contains("references/releases.md comes two times"), "{error}");
    }

    #[test]
    fn a_reference_template_must_be_a_markdown_file() {
        let source = source_with(TEMPLATE_TEXT);
        let references = source.path().join("demo").join(REFERENCES);
        fs::create_dir(&references).expect("the references folder");
        fs::write(references.join("notes.txt"), "notes\n").expect("a text file");

        let error = generate(source.path(), "9.9.9").expect_err("a file that is not Markdown");

        assert!(error.contains("notes.txt"), "{error}");
    }

    #[test]
    fn an_unknown_marker_is_an_error() {
        let source = source_with("# Demo\n<!-- generated:nope -->\n");

        let error = generate(source.path(), "9.9.9").expect_err("an unknown marker");

        assert!(error.contains("line 2: unknown marker"), "{error}");
    }

    #[test]
    fn a_group_with_no_command_is_an_error() {
        let source = source_with("# Demo\n<!-- generated:commands nothing -->\n");

        let error = generate(source.path(), "9.9.9").expect_err("an empty group");

        assert!(error.contains("no command in the group nothing"), "{error}");
    }

    #[test]
    fn write_makes_the_folder_equal_to_the_output() {
        let out = tempfile::tempdir().expect("a temp dir");
        let old = out.path().join("old/SKILL.md");
        fs::create_dir_all(old.parent().expect("a parent")).expect("an old skill");
        fs::write(&old, "old").expect("an old file");
        let files = vec![File {
            path: "demo/references/x.md".to_owned(),
            content: "x\n".to_owned(),
        }];

        write(out.path(), &files).expect("the write");

        assert_eq!(crate::check::read_tree(out.path()).expect("the tree"), files);
        assert!(!out.path().join("old").exists(), "the empty old folder is gone");
    }
}
