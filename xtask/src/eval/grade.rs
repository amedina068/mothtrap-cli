//! The grader of the skill eval. It is code, not a judge model (section 4.4
//! of docs/PLAN.md).
//!
//! - Trigger: the answer loads one of the expected skills. For a negative
//!   prompt, it loads no skill.
//! - Commands: each `mothtrap` command of the answer parses with the clap
//!   tree, with the parser of the skill command check. Each expected command
//!   matches one planned command. A negative prompt plans no `mothtrap`
//!   command.

use clap::ArgMatches;
use clap::parser::ValueSource;
use serde::Deserialize;

use crate::{check, shell};

/// The skill names of the eval.
pub const SKILLS: [&str; 3] = ["mothtrap", "mothtrap-release", "mothtrap-triage"];

/// The file of the prompts.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptFile {
    pub prompt: Vec<Prompt>,
}

/// One prompt of `evals/prompts.toml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prompt {
    pub id: String,
    /// The text of the user. The key in the file is `prompt`.
    #[serde(rename = "prompt")]
    pub text: String,
    /// The skills that a correct answer can load. Empty for a negative prompt.
    pub skills: Vec<String>,
    /// The commands that a correct answer must plan.
    pub expect: Vec<Expect>,
}

impl Prompt {
    /// True for a prompt that must load no skill.
    pub fn is_negative(&self) -> bool {
        self.skills.is_empty()
    }
}

/// One expected command, or a list of commands where one match is enough.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Expect {
    One(String),
    Any(Vec<String>),
}

impl Expect {
    /// The command lines of this item.
    pub fn options(&self) -> Vec<&str> {
        match self {
            Self::One(line) => vec![line.as_str()],
            Self::Any(lines) => lines.iter().map(String::as_str).collect(),
        }
    }
}

/// The answer of the model: the skills that it loads and the commands that
/// it plans.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub commands: Vec<String>,
}

/// The grade of one answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grade {
    pub trigger: bool,
    pub commands: bool,
    /// One line for each fault. Empty when the answer passes.
    pub problems: Vec<String>,
}

impl Grade {
    pub fn passed(&self) -> bool {
        self.trigger && self.commands
    }

    /// The grade of an answer that the grader cannot read.
    pub fn unreadable(problem: String) -> Self {
        Self {
            trigger: false,
            commands: false,
            problems: vec![problem],
        }
    }
}

/// Checks the prompt file: unique ids, known skills, and expected commands
/// that parse with clap. The result has one line for each fault.
pub fn validate(prompts: &[Prompt]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for prompt in prompts {
        let id = &prompt.id;
        if id.trim().is_empty() || !ids.insert(id.clone()) {
            problems.push(format!("the id {id:?} is empty or not unique"));
        }
        if prompt.text.trim().is_empty() {
            problems.push(format!("{id}: the prompt is empty"));
        }
        for skill in &prompt.skills {
            if !SKILLS.contains(&skill.as_str()) {
                problems.push(format!("{id}: {skill} is not a skill of the eval"));
            }
        }
        if prompt.is_negative() && !prompt.expect.is_empty() {
            problems.push(format!("{id}: a negative prompt expects no command"));
        }
        if !prompt.is_negative() && prompt.expect.is_empty() {
            problems.push(format!("{id}: a positive prompt needs one or more expected commands"));
        }
        for expect in &prompt.expect {
            let options = expect.options();
            if options.is_empty() {
                problems.push(format!("{id}: an expected list is empty"));
            }
            for line in options {
                if let Err(problem) = pattern(line) {
                    problems.push(format!("{id}: {problem}"));
                }
            }
        }
    }
    problems
}

/// Parses one expected command into its clap matches.
fn pattern(line: &str) -> Result<ArgMatches, String> {
    let found = shell::invocations(line)?;
    let [words] = found.as_slice() else {
        return Err(format!("{line:?} must hold one mothtrap command"));
    };
    match check::parse_matches(words) {
        Ok(Some(matches)) => Ok(matches),
        Ok(None) => Err(format!("{line:?} only prints the help")),
        Err(problem) => Err(format!("{line:?} does not parse: {problem}")),
    }
}

/// Grades one answer against its prompt.
pub fn grade(prompt: &Prompt, answer: &Answer) -> Grade {
    let mut problems = Vec::new();

    let loaded: Vec<&str> = answer
        .skills
        .iter()
        .map(|skill| skill.trim())
        .filter(|skill| !skill.is_empty() && !skill.eq_ignore_ascii_case("none"))
        .collect();
    let trigger = if prompt.is_negative() {
        loaded.is_empty()
    } else {
        loaded
            .iter()
            .any(|skill| prompt.skills.iter().any(|want| want == skill))
    };
    if !trigger {
        problems.push(format!(
            "trigger: loaded {loaded:?}, expected {}",
            if prompt.is_negative() {
                "no skill".to_owned()
            } else {
                format!("one of {:?}", prompt.skills)
            }
        ));
    }

    // Each mothtrap command of the answer, with its clap matches.
    let mut planned = Vec::new();
    let mut commands = true;
    for line in &answer.commands {
        match shell::invocations(line) {
            Err(problem) => {
                commands = false;
                problems.push(format!("command {line:?}: {problem}"));
            }
            Ok(found) => {
                for words in found {
                    match check::parse_matches(&words) {
                        Ok(Some(matches)) => planned.push(matches),
                        Ok(None) => {}
                        Err(problem) => {
                            commands = false;
                            problems.push(format!("command {:?} does not parse: {problem}", words.join(" ")));
                        }
                    }
                }
            }
        }
    }

    if prompt.is_negative() {
        if !planned.is_empty() {
            commands = false;
            problems.push(format!("planned {} mothtrap command(s), expected none", planned.len()));
        }
    } else {
        for expect in &prompt.expect {
            let options = expect.options();
            let found = options
                .iter()
                .any(|line| pattern(line).is_ok_and(|want| planned.iter().any(|have| satisfies(&want, have))));
            if !found {
                commands = false;
                problems.push(format!("no planned command matches {}", options.join(" or ")));
            }
        }
    }

    Grade {
        trigger,
        commands,
        problems,
    }
}

/// The names of the subcommands and the matches of the last one.
fn leaf(matches: &ArgMatches) -> (Vec<&str>, &ArgMatches) {
    let mut path = Vec::new();
    let mut current = matches;
    while let Some((name, sub)) = current.subcommand() {
        path.push(name);
        current = sub;
    }
    (path, current)
}

/// The raw values of one argument, as text.
fn raw(matches: &ArgMatches, id: &str) -> Option<Vec<String>> {
    matches
        .try_get_raw(id)
        .ok()
        .flatten()
        .map(|values| values.map(|value| value.to_string_lossy().into_owned()).collect())
}

/// The ids of the arguments of one subcommand, with the global flags. The
/// matches also hold the ids of the argument groups of clap derive, which
/// are not arguments.
fn argument_ids(path: &[&str]) -> Vec<String> {
    let mut command = mothtrap_cli::registry::command();
    // The build copies the global flags into each subcommand.
    command.build();
    let mut current = &command;
    for name in path {
        match current.find_subcommand(name) {
            Some(sub) => current = sub,
            None => return Vec::new(),
        }
    }
    current
        .get_arguments()
        .map(|arg| arg.get_id().as_str().to_owned())
        .collect()
}

/// True when `have` runs the subcommand of `want` with each argument that
/// the command line of `want` gives. `*` matches any value. A value that
/// `have` gets from a default also counts.
pub fn satisfies(want: &ArgMatches, have: &ArgMatches) -> bool {
    let (want_path, want) = leaf(want);
    let (have_path, have) = leaf(have);
    if want_path != have_path {
        return false;
    }
    let arguments = argument_ids(&want_path);
    want.ids().all(|id| {
        let id = id.as_str();
        if !arguments.iter().any(|argument| argument == id) || want.value_source(id) != Some(ValueSource::CommandLine) {
            return true;
        }
        let Some(have_values) = raw(have, id) else {
            return false;
        };
        raw(want, id)
            .unwrap_or_default()
            .iter()
            .all(|value| value == "*" || have_values.contains(value))
    })
}

/// Reads the answer from the text of the model: one JSON object, maybe in a
/// code fence or after other text.
pub fn parse_answer(text: &str) -> Result<Answer, String> {
    let start = text.find('{');
    let end = text.rfind('}');
    let (Some(start), Some(end)) = (start, end) else {
        return Err("the answer has no JSON object".to_owned());
    };
    if end < start {
        return Err("the answer has no JSON object".to_owned());
    }
    serde_json::from_str(&text[start..=end]).map_err(|error| format!("the answer is not the JSON shape: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(skills: &[&str], expect: &[&str]) -> Prompt {
        Prompt {
            id: "test".to_owned(),
            text: "A task.".to_owned(),
            skills: skills.iter().map(|skill| (*skill).to_owned()).collect(),
            expect: expect.iter().map(|line| Expect::One((*line).to_owned())).collect(),
        }
    }

    fn answer(skills: &[&str], commands: &[&str]) -> Answer {
        Answer {
            skills: skills.iter().map(|skill| (*skill).to_owned()).collect(),
            commands: commands.iter().map(|line| (*line).to_owned()).collect(),
        }
    }

    fn matches(line: &str) -> ArgMatches {
        pattern(line).expect("a valid command")
    }

    #[test]
    fn a_command_matches_with_other_flags_and_another_order() {
        let want = matches("mothtrap issues resolve MOTH-42 --in-release abc123");
        for have in [
            "mothtrap issues resolve MOTH-42 --in-release abc123",
            "mothtrap issues resolve --in-release=abc123 MOTH-42 --json",
            "mothtrap issues resolve MOTH-41 MOTH-42 --in-release abc123 --project shop",
        ] {
            assert!(satisfies(&want, &matches(have)), "{have}");
        }
    }

    #[test]
    fn a_command_with_another_value_or_subcommand_does_not_match() {
        let want = matches("mothtrap issues resolve MOTH-42 --in-release abc123");
        for have in [
            "mothtrap issues resolve MOTH-42 --in-release abc124",
            "mothtrap issues resolve MOTH-43 --in-release abc123",
            "mothtrap issues resolve MOTH-42 --next-release",
            "mothtrap issues unresolve MOTH-42",
        ] {
            assert!(!satisfies(&want, &matches(have)), "{have}");
        }
    }

    #[test]
    fn a_star_matches_any_value_and_a_flag_must_be_there() {
        let want = matches("mothtrap sourcemaps upload dist --release * --delete-after");
        assert!(satisfies(
            &want,
            &matches(r#"mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --delete-after"#)
        ));
        assert!(!satisfies(
            &want,
            &matches("mothtrap sourcemaps upload dist --release abc")
        ));
    }

    #[test]
    fn a_global_flag_and_a_default_value_count() {
        let want = matches("mothtrap issues list --project shop --env production");
        assert!(satisfies(
            &want,
            &matches("mothtrap issues list --env production --status unresolved --project shop")
        ));
        assert!(!satisfies(&want, &matches("mothtrap issues list --env production")));
        // --client claude is the default of mcp connect.
        let want = matches("mothtrap mcp connect --client claude");
        assert!(satisfies(&want, &matches("mothtrap mcp connect")));
    }

    #[test]
    fn a_correct_answer_passes() {
        let grade = grade(
            &prompt(
                &["mothtrap-triage"],
                &["mothtrap issues resolve MOTH-42 --in-release abc123"],
            ),
            &answer(
                &["mothtrap", "mothtrap-triage"],
                &[
                    "mothtrap issues show MOTH-42 --fields id,title",
                    "mothtrap issues resolve MOTH-42 --in-release abc123",
                    "git log -1",
                ],
            ),
        );
        assert_eq!(grade.problems, Vec::<String>::new());
        assert!(grade.passed());
    }

    #[test]
    fn a_wrong_skill_fails_the_trigger_only() {
        let grade = grade(
            &prompt(
                &["mothtrap-release"],
                &["mothtrap deploys new --release v1 --env production"],
            ),
            &answer(
                &["mothtrap-triage"],
                &["mothtrap deploys new --release v1 --env production"],
            ),
        );
        assert!(!grade.trigger);
        assert!(grade.commands);
        assert!(!grade.passed());
    }

    #[test]
    fn a_command_that_does_not_parse_fails() {
        let grade = grade(
            &prompt(
                &["mothtrap-triage"],
                &["mothtrap issues resolve MOTH-42 --in-release abc123"],
            ),
            &answer(
                &["mothtrap-triage"],
                &[
                    "mothtrap issues resolve MOTH-42 --in-release abc123",
                    "mothtrap issues close MOTH-42",
                ],
            ),
        );
        assert!(grade.trigger);
        assert!(!grade.commands);
        assert!(grade.problems[0].contains("does not parse"), "{:?}", grade.problems);
    }

    #[test]
    fn a_missing_command_fails() {
        let grade = grade(
            &prompt(
                &["mothtrap-triage"],
                &["mothtrap issues resolve MOTH-42 --in-release abc123"],
            ),
            &answer(&["mothtrap-triage"], &["mothtrap issues resolve MOTH-42"]),
        );
        assert!(!grade.commands);
        assert!(
            grade.problems[0].starts_with("no planned command matches"),
            "{:?}",
            grade.problems
        );
    }

    #[test]
    fn one_match_of_a_list_is_enough() {
        let mut item = prompt(&["mothtrap-triage"], &[]);
        item.expect = vec![Expect::Any(vec![
            "mothtrap issues mute MOTH-310 --for 24h".to_owned(),
            "mothtrap issues mute MOTH-310 --for 1d".to_owned(),
        ])];
        let grade = grade(
            &item,
            &answer(&["mothtrap-triage"], &["mothtrap issues mute MOTH-310 --for 1d"]),
        );
        assert!(grade.passed(), "{:?}", grade.problems);
    }

    #[test]
    fn a_negative_prompt_needs_no_skill_and_no_mothtrap_command() {
        let item = prompt(&[], &[]);
        assert!(grade(&item, &answer(&[], &["npm test -- reducer"])).passed());
        assert!(grade(&item, &answer(&["none"], &[])).passed());
        let triggered = grade(&item, &answer(&["mothtrap"], &[]));
        assert!(!triggered.trigger);
        let planned = grade(&item, &answer(&[], &["mothtrap doctor"]));
        assert!(planned.trigger);
        assert!(!planned.commands);
    }

    #[test]
    fn the_answer_is_read_from_a_code_fence() {
        let text = "Here is the plan.\n```json\n{\"skills\": [\"mothtrap\"], \"commands\": [\"mothtrap doctor\"]}\n```";
        assert_eq!(parse_answer(text), Ok(answer(&["mothtrap"], &["mothtrap doctor"])));
        assert!(parse_answer("No JSON here.").is_err());
        assert!(parse_answer("{\"skills\": \"mothtrap\"}").is_err());
    }

    #[test]
    fn validate_finds_each_fault() {
        let mut duplicate = prompt(&["mothtrap"], &["mothtrap doctor"]);
        duplicate.id = "test".to_owned();
        let problems = validate(&[
            prompt(&["mothtrap"], &["mothtrap doctor"]),
            duplicate,
            prompt(&["mothtrap-ops"], &["mothtrap issues close 1"]),
            prompt(&[], &["mothtrap doctor"]),
            prompt(&["mothtrap"], &[]),
        ]);
        let text = problems.join("\n");
        assert!(text.contains("not unique"), "{text}");
        assert!(text.contains("mothtrap-ops is not a skill"), "{text}");
        assert!(text.contains("does not parse"), "{text}");
        assert!(text.contains("a negative prompt expects no command"), "{text}");
        assert!(text.contains("a positive prompt needs"), "{text}");
    }

    #[test]
    fn the_prompt_file_is_valid() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../evals/prompts.toml");
        let text = std::fs::read_to_string(path).expect("read evals/prompts.toml");
        let file: PromptFile = toml::from_str(&text).expect("the prompt file parses");
        assert_eq!(validate(&file.prompt), Vec::<String>::new());
        let positive = file.prompt.iter().filter(|prompt| !prompt.is_negative()).count();
        let negative = file.prompt.len() - positive;
        assert_eq!(positive, 12, "the plan has 12 tasks");
        assert!(negative >= 3, "keep negative prompts");
        for skill in SKILLS {
            assert!(
                file.prompt
                    .iter()
                    .any(|prompt| prompt.skills.first().is_some_and(|first| first == skill)),
                "no prompt is mainly for {skill}"
            );
        }
    }
}
