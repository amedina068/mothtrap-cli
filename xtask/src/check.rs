//! The skill checks of CI (section 4.3 of docs/PLAN.md). They need no
//! network. Each check returns its problems, one line each. No problem means
//! that the check passed.

use std::fs;
use std::path::Path;

use clap::ArgMatches;
use clap::error::ErrorKind;
use mothtrap_cli::skills::marker;
use regex::Regex;

use crate::generate::File;
use crate::shell;

/// The six frontmatter fields of the Agent Skills spec.
const FIELDS: [&str; 6] = [
    "name",
    "description",
    "license",
    "compatibility",
    "metadata",
    "allowed-tools",
];

/// A `SKILL.md` has fewer lines than this.
const MAX_SKILL_LINES: usize = 500;

/// The highest number of characters of a `description`.
const MAX_DESCRIPTION: usize = 1024;

/// The files under `dir`, as paths with `/`, sorted by path. A missing
/// folder has no files.
pub fn read_tree(dir: &Path) -> Result<Vec<File>, String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<File>) -> Result<(), String> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("Cannot read {} ({error}).", dir.display())),
        };
        for entry in entries {
            let path = entry
                .map_err(|error| format!("Cannot read {} ({error}).", dir.display()))?
                .path();
            if path.is_dir() {
                walk(&path, root, out)?;
                continue;
            }
            let content =
                fs::read_to_string(&path).map_err(|error| format!("Cannot read {} ({error}).", path.display()))?;
            let relative = path.strip_prefix(root).unwrap_or(&path);
            out.push(File {
                path: relative.to_string_lossy().replace('\\', "/"),
                content,
            });
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// Check 1, drift: the committed files are equal to the generator output.
pub fn drift(expected: &[File], actual: &[File]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in expected {
        match actual.iter().find(|other| other.path == file.path) {
            None => problems.push(format!("skills/{} is missing. Run cargo xtask skills.", file.path)),
            Some(other) if other.content != file.content => problems.push(format!(
                "skills/{} is not equal to the generator output. Run cargo xtask skills.",
                file.path
            )),
            Some(_) => {}
        }
    }
    for file in actual {
        if !expected.iter().any(|other| other.path == file.path) {
            problems.push(format!(
                "skills/{} is not a generator output. Run cargo xtask skills.",
                file.path
            ));
        }
    }
    problems
}

/// Check 2, format: the frontmatter, the folder layout, the marker, the
/// length limits and the relative links.
pub fn format(files: &[File], version: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut skills: Vec<&str> = files.iter().filter_map(|file| file.path.split('/').next()).collect();
    skills.dedup();
    for skill in skills {
        if !files.iter().any(|file| file.path == format!("{skill}/SKILL.md")) {
            problems.push(format!("skills/{skill} has no SKILL.md."));
        }
    }
    for file in files {
        let parts: Vec<&str> = file.path.split('/').collect();
        let layout_ok = match parts.as_slice() {
            [_, "SKILL.md"] => true,
            [_, "references", name] => Path::new(name).extension().is_some_and(|ext| ext == "md"),
            _ => false,
        };
        if !layout_ok {
            problems.push(format!(
                "skills/{}: a skill holds only SKILL.md and references/<name>.md.",
                file.path
            ));
        }
        match marker(&file.content) {
            None => problems.push(format!(
                "skills/{}: the last line is not a mothtrap-cli marker.",
                file.path
            )),
            Some(found) if !found.intact => problems.push(format!(
                "skills/{}: the hash of the marker does not match the text.",
                file.path
            )),
            Some(found) if found.version != version => problems.push(format!(
                "skills/{}: the marker has version {}, not {version}.",
                file.path, found.version
            )),
            Some(_) => {}
        }
        if let [folder, "SKILL.md"] = parts.as_slice() {
            problems.extend(frontmatter(&file.path, folder, &file.content, version));
            let lines = file.content.lines().count();
            if lines >= MAX_SKILL_LINES {
                problems.push(format!(
                    "skills/{}: {lines} lines. A SKILL.md has fewer than {MAX_SKILL_LINES} lines.",
                    file.path
                ));
            }
        }
        problems.extend(links(file, files));
    }
    problems
}

/// The problems of the frontmatter of one `SKILL.md`.
fn frontmatter(path: &str, folder: &str, content: &str, version: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut lines = content.lines();
    if lines.next() != Some("---") {
        return vec![format!("skills/{path}: the file does not start with a --- line.")];
    }
    let block: Vec<&str> = lines.take_while(|line| *line != "---").collect();
    let mut keys: Vec<&str> = Vec::new();
    let mut name = None;
    let mut description = None;
    let mut metadata: Vec<(&str, &str)> = Vec::new();
    let mut in_metadata = false;
    for line in &block {
        if let Some(inner) = line.strip_prefix("  ") {
            if !in_metadata {
                problems.push(format!(
                    "skills/{path}: the indented line {line:?} is not under metadata."
                ));
                continue;
            }
            match inner.split_once(": ") {
                Some((key, value)) => metadata.push((key, value.trim())),
                None => problems.push(format!("skills/{path}: the metadata line {line:?} is not key: value.")),
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            problems.push(format!("skills/{path}: the line {line:?} is not key: value."));
            continue;
        };
        let value = value.trim();
        in_metadata = key == "metadata";
        if !FIELDS.contains(&key) {
            problems.push(format!(
                "skills/{path}: {key} is not one of the six standard fields ({}).",
                FIELDS.join(", ")
            ));
        }
        if keys.contains(&key) {
            problems.push(format!("skills/{path}: {key} comes two times."));
        }
        keys.push(key);
        if !in_metadata && !plain_scalar(value) {
            problems.push(format!(
                "skills/{path}: the value of {key} is not a plain YAML text (no \": \", no \" #\", no special first character)."
            ));
        }
        match key {
            "name" => name = Some(value),
            "description" => description = Some(value),
            _ => {}
        }
    }

    match name {
        None => problems.push(format!("skills/{path}: the frontmatter has no name.")),
        Some(name) => {
            if name != folder {
                problems.push(format!(
                    "skills/{path}: the name {name} is not the folder name {folder}."
                ));
            }
            if !valid_name(name) {
                problems.push(format!(
                    "skills/{path}: the name {name} must have 1 to 64 characters: a-z, 0-9 and single hyphens inside."
                ));
            }
        }
    }
    match description {
        None => problems.push(format!("skills/{path}: the frontmatter has no description.")),
        Some(description) => {
            let length = description.chars().count();
            if length == 0 || length > MAX_DESCRIPTION {
                problems.push(format!(
                    "skills/{path}: the description has {length} characters. The limits are 1 and {MAX_DESCRIPTION}."
                ));
            }
        }
    }
    let value_of = |wanted: &str| metadata.iter().find(|(key, _)| *key == wanted).map(|(_, value)| *value);
    if value_of("author") != Some("mothtrap") {
        problems.push(format!("skills/{path}: metadata.author must be mothtrap."));
    }
    if value_of("mothtrap-cli-version") != Some(version) {
        problems.push(format!(
            "skills/{path}: metadata.mothtrap-cli-version must be {version}."
        ));
    }
    problems
}

/// The name rule of the Agent Skills spec.
fn valid_name(name: &str) -> bool {
    let length = name.chars().count();
    (1..=64).contains(&length)
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// True for a YAML value that needs no quotes.
fn plain_scalar(value: &str) -> bool {
    let special_start = value.chars().next().is_some_and(|c| "-?:,[]{}#&*!|>'\"%@`".contains(c));
    !special_start && !value.contains(": ") && !value.contains(" #") && !value.ends_with(':')
}

/// The relative links of a file that point to no file of the skills.
fn links(file: &File, files: &[File]) -> Vec<String> {
    let pattern = Regex::new(r"\]\(([^)\s]+)\)").expect("a valid regex");
    let mut dir: Vec<&str> = file.path.split('/').collect();
    dir.pop();
    let mut problems = Vec::new();
    for line in outside_code(&file.content) {
        for found in pattern.captures_iter(line) {
            let target = &found[1];
            if target.starts_with('#') || target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            let target = target.split('#').next().unwrap_or(target);
            let mut parts = dir.clone();
            let mut valid = true;
            for part in target.split('/') {
                match part {
                    "" | "." => {}
                    ".." => valid &= parts.pop().is_some(),
                    other => parts.push(other),
                }
            }
            let resolved = parts.join("/");
            if !valid || !files.iter().any(|other| other.path == resolved) {
                problems.push(format!("skills/{}: the link {target} points to no file.", file.path));
            }
        }
    }
    problems
}

/// The lines outside the fenced code blocks.
fn outside_code(content: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut in_code = false;
    for line in content.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        } else if !in_code {
            lines.push(line);
        }
    }
    lines
}

/// Check 3, commands: each `mothtrap` command in a code block parses with
/// the clap tree of the binary. A block with the info string `text` is not
/// a command block.
pub fn commands(files: &[File]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files {
        let mut in_code = false;
        let mut text_block = false;
        let mut pending = String::new();
        for (index, line) in file.content.lines().enumerate() {
            if let Some(info) = line.trim_start().strip_prefix("```") {
                in_code = !in_code;
                text_block = in_code && info.trim() == "text";
                pending.clear();
                continue;
            }
            if !in_code || text_block {
                continue;
            }
            // A line that ends with a backslash goes on in the next line.
            if let Some(start) = line.strip_suffix('\\') {
                pending.push_str(start);
                pending.push(' ');
                continue;
            }
            let full = format!("{pending}{line}");
            pending.clear();
            let place = format!("skills/{}:{}", file.path, index + 1);
            match shell::invocations(&full) {
                Err(error) => problems.push(format!("{place}: {error}.")),
                Ok(found) => {
                    for words in found {
                        if let Err(error) = parse(&words) {
                            problems.push(format!("{place}: {} does not parse: {error}", words.join(" ")));
                        }
                    }
                }
            }
        }
    }
    problems
}

/// Parses one command with the clap tree of the binary. `--help` stops clap
/// with an error kind that is not a failure.
fn parse(words: &[String]) -> Result<(), String> {
    parse_matches(words).map(|_| ())
}

/// Parses one command with the clap tree of the binary and gives its
/// matches. `--help` and `--version` give `None`, because clap stops before
/// it has matches. The skill eval uses the same parser.
pub fn parse_matches(words: &[String]) -> Result<Option<ArgMatches>, String> {
    match mothtrap_cli::registry::command().try_get_matches_from(words) {
        Ok(matches) => Ok(Some(matches)),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp
                    | ErrorKind::DisplayVersion
                    | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error.to_string().lines().next().unwrap_or_default().to_owned()),
    }
}

/// Check 4, secrets: no text looks like a token or a project key. The
/// problem names only the file and the line, never the text.
pub fn secrets(files: &[File]) -> Vec<String> {
    let token = Regex::new(r"\d+\|[A-Za-z0-9]{20,}").expect("a valid regex");
    let key = Regex::new(r"\b(mts|mtp)_[A-Za-z0-9]").expect("a valid regex");
    let mut problems = Vec::new();
    for file in files {
        for (index, line) in file.content.lines().enumerate() {
            if token.is_match(line) {
                problems.push(format!(
                    "skills/{}:{}: the line has a text that looks like an API token.",
                    file.path,
                    index + 1
                ));
            }
            if key.is_match(line) {
                problems.push(format!(
                    "skills/{}:{}: the line has a text that looks like a project key (mts_ or mtp_).",
                    file.path,
                    index + 1
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use mothtrap_cli::skills::stamp;

    const VERSION: &str = "9.9.9";

    fn skill_md(name: &str, description: &str, body: &str) -> File {
        File {
            path: format!("{name}/SKILL.md"),
            content: stamp(
                &format!(
                    "---\nname: {name}\ndescription: {description}\nmetadata:\n  author: mothtrap\n  mothtrap-cli-version: {VERSION}\n---\n\n{body}"
                ),
                VERSION,
            ),
        }
    }

    fn file(path: &str, body: &str) -> File {
        File {
            path: path.to_owned(),
            content: stamp(body, VERSION),
        }
    }

    #[test]
    fn drift_finds_a_changed_a_missing_and_an_extra_file() {
        let expected = vec![file("a/SKILL.md", "one"), file("a/references/x.md", "two")];
        assert_eq!(drift(&expected, &expected), Vec::<String>::new());

        let mut changed = expected.clone();
        changed[0].content.push_str("edit\n");
        let problems = drift(&expected, &changed);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("skills/a/SKILL.md is not equal"), "{problems:?}");

        let problems = drift(&expected, &expected[..1]);
        assert!(
            problems[0].contains("skills/a/references/x.md is missing"),
            "{problems:?}"
        );

        let mut extra = expected.clone();
        extra.push(file("a/references/y.md", "three"));
        let problems = drift(&expected, &extra);
        assert!(problems[0].contains("y.md is not a generator output"), "{problems:?}");
    }

    #[test]
    fn drift_finds_a_change_on_the_disk() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let expected = vec![file("a/SKILL.md", "one")];
        crate::generate::write(dir.path(), &expected).expect("the write");
        assert_eq!(
            drift(&expected, &read_tree(dir.path()).expect("the tree")),
            Vec::<String>::new()
        );

        fs::write(dir.path().join("a/SKILL.md"), "changed by hand\n").expect("an edit");

        let problems = drift(&expected, &read_tree(dir.path()).expect("the tree"));
        assert_eq!(problems.len(), 1, "{problems:?}");
    }

    #[test]
    fn a_valid_skill_passes_the_format_check() {
        let files = vec![
            skill_md(
                "demo",
                "Demo skill. Use for tests.",
                "Read [the issues](references/issues.md).\n",
            ),
            file("demo/references/issues.md", "# Issues\n"),
        ];

        assert_eq!(format(&files, VERSION), Vec::<String>::new());
    }

    #[test]
    fn the_format_check_catches_a_bad_frontmatter() {
        let cases = [
            (skill_md("demo", "Use for: tests.", ""), "plain YAML"),
            (skill_md("demo", "", ""), "description has 0 characters"),
            (
                skill_md("demo", &"x".repeat(1025), ""),
                "description has 1025 characters",
            ),
            (
                File {
                    path: "other/SKILL.md".to_owned(),
                    content: skill_md("demo", "Demo.", "").content,
                },
                "is not the folder name",
            ),
            (skill_md("Demo--x", "Demo.", ""), "1 to 64 characters"),
            (
                file("demo/SKILL.md", "# No frontmatter\n"),
                "does not start with a --- line",
            ),
            (
                file(
                    "demo/SKILL.md",
                    "---\nname: demo\ndescription: Demo.\nversion: 1\nmetadata:\n  author: mothtrap\n  mothtrap-cli-version: 9.9.9\n---\n",
                ),
                "version is not one of the six standard fields",
            ),
            (
                file(
                    "demo/SKILL.md",
                    "---\nname: demo\ndescription: Demo.\nmetadata:\n  author: someone\n  mothtrap-cli-version: 0.0.1\n---\n",
                ),
                "metadata.author must be mothtrap",
            ),
        ];
        for (skill, expected) in cases {
            let problems = format(&[skill], VERSION);
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "{expected}: {problems:?}"
            );
        }
    }

    #[test]
    fn the_format_check_catches_a_marker_a_length_and_a_link() {
        let mut edited = skill_md("demo", "Demo.", "Body.\n");
        edited.content = edited.content.replace("Body.", "Changed.");
        assert!(
            format(&[edited], VERSION)
                .iter()
                .any(|problem| problem.contains("hash"))
        );

        let unmarked = File {
            path: "demo/SKILL.md".to_owned(),
            content: "---\nname: demo\n---\n".to_owned(),
        };
        assert!(
            format(&[unmarked], VERSION)
                .iter()
                .any(|problem| problem.contains("marker"))
        );

        let long = skill_md("demo", "Demo.", &"line\n".repeat(MAX_SKILL_LINES));
        assert!(format(&[long], VERSION).iter().any(|problem| problem.contains("lines")));

        let broken = skill_md(
            "demo",
            "Demo.",
            "See [x](references/missing.md) and [y](https://x.example).\n",
        );
        let problems = format(&[broken], VERSION);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains("references/missing.md points to no file"),
            "{problems:?}"
        );

        let stray = file("demo/scripts/run.sh", "echo\n");
        let problems = format(&[skill_md("demo", "Demo.", ""), stray], VERSION);
        assert!(
            problems.iter().any(|problem| problem.contains("holds only")),
            "{problems:?}"
        );
    }

    #[test]
    fn each_example_must_parse_with_clap() {
        let good = file(
            "demo/SKILL.md",
            "```sh\nmothtrap issues list --status unresolved\necho \"$T\" | mothtrap auth login --with-token\nmothtrap issues show --help\n```\n",
        );
        assert_eq!(commands(&[good]), Vec::<String>::new());

        let bad = file(
            "demo/SKILL.md",
            "Text with mothtrap issues explode outside a block.\n\n```sh\nmothtrap issues explode\nmothtrap issues list --no-such-flag\n```\n\n```text\nmothtrap issues list [OPTIONS]\n```\n",
        );
        let problems = commands(&[bad]);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems[0].starts_with("skills/demo/SKILL.md:4: mothtrap issues explode does not parse"),
            "{problems:?}"
        );
        assert!(problems[1].contains("--no-such-flag"), "{problems:?}");
    }

    #[test]
    fn a_line_with_a_backslash_goes_on_in_the_next_line() {
        let skill = file(
            "demo/SKILL.md",
            "```sh\nmothtrap sourcemaps upload dist \\\n  --release abc123\n```\n",
        );

        assert_eq!(commands(&[skill]), Vec::<String>::new());
    }

    #[test]
    fn the_secret_scan_catches_a_fake_token_and_a_key() {
        let clean = file(
            "demo/SKILL.md",
            "Exit code | 21 | not found\nRun mothtrap auth login.\n",
        );
        assert_eq!(secrets(&[clean]), Vec::<String>::new());

        let fake_token = format!("export MOTHTRAP_TOKEN={}|{}\n", 12, "a".repeat(40));
        let fake_key = format!("key: mts_{}\n", "0".repeat(32));
        let leaky = file("demo/references/x.md", &format!("{fake_token}{fake_key}"));
        let problems = secrets(&[leaky]);

        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("skills/demo/references/x.md:1: "), "{problems:?}");
        assert!(problems[0].contains("API token"), "{problems:?}");
        assert!(problems[1].contains("project key"), "{problems:?}");
        assert!(
            !problems.iter().any(|problem| problem.contains("aaaa")),
            "the scan never prints the text"
        );
    }
}
