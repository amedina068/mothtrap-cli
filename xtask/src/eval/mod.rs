//! `cargo xtask eval`: the LLM eval of the skills (section 4.4 of
//! docs/PLAN.md).
//!
//! The eval sends each prompt of `evals/prompts.toml` to one model, with the
//! three `SKILL.md` files as the system text. The model names the skills
//! that it loads and plans the commands, as JSON. Code grades each answer
//! (see [`grade`]). The eval fails under the pass mark of the plan: 10 of
//! 12, as a share of all the prompts.
//!
//! - `ANTHROPIC_API_KEY` is the key. With no key, the eval skips and exits 0.
//! - `--model <ID>` or `MOTHTRAP_EVAL_MODEL` selects the model. The default
//!   is [`DEFAULT_MODEL`].
//! - `ANTHROPIC_BASE_URL` replaces the API URL. The tests use it.

mod api;
pub mod grade;

use std::fmt::Write as _;
use std::path::Path;

use grade::{Grade, Prompt, PromptFile, SKILLS};

/// The prompt file, relative to the workspace root.
pub const PROMPTS_FILE: &str = "evals/prompts.toml";

/// The default model: a small and cheap model, pinned by its id.
pub const DEFAULT_MODEL: &str = "claude-haiku-5-5";

/// The env variable of the API key.
pub const KEY_ENV: &str = "ANTHROPIC_API_KEY";

/// The env variable that selects the model.
pub const MODEL_ENV: &str = "MOTHTRAP_EVAL_MODEL";

/// The env variable that replaces the API URL.
pub const BASE_URL_ENV: &str = "ANTHROPIC_BASE_URL";

/// The URL of the Anthropic API.
const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";

/// The pass mark of the plan: 10 of 12 prompts.
const PASS_MARK: (usize, usize) = (10, 12);

/// The usage line of the eval.
pub const USAGE: &str = "Usage: cargo xtask eval [--model <ID>]";

/// The result of one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// No API key. The eval sent nothing.
    Skipped,
    Passed,
    Failed,
}

/// The options of the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub model: String,
}

/// Reads the command line. The flag wins over the env variable.
pub fn parse_args(args: &[&str], env_model: Option<String>) -> Result<Options, String> {
    let mut model = env_model.unwrap_or_else(|| DEFAULT_MODEL.to_owned());
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match *arg {
            "--model" => match rest.next() {
                Some(value) if !value.trim().is_empty() => value.trim().clone_into(&mut model),
                _ => return Err("--model needs a model id".to_owned()),
            },
            other => {
                if let Some(value) = other.strip_prefix("--model=")
                    && !value.trim().is_empty()
                {
                    value.trim().clone_into(&mut model);
                } else {
                    return Err(format!("unknown argument {other}"));
                }
            }
        }
    }
    Ok(Options { model })
}

/// Reads and checks the prompt file.
pub fn load_prompts(root: &Path) -> Result<Vec<Prompt>, String> {
    let path = root.join(PROMPTS_FILE);
    let text = std::fs::read_to_string(&path).map_err(|error| format!("read {PROMPTS_FILE}: {error}"))?;
    let file: PromptFile = toml::from_str(&text).map_err(|error| format!("{PROMPTS_FILE}: {error}"))?;
    let problems = grade::validate(&file.prompt);
    if problems.is_empty() {
        Ok(file.prompt)
    } else {
        Err(format!("{PROMPTS_FILE} has faults:\n  {}", problems.join("\n  ")))
    }
}

/// The system text: the rules of the answer, then each skill with its
/// description and its full `SKILL.md`.
pub fn system_prompt(skills_dir: &Path) -> Result<String, String> {
    let mut text = String::from(
        "You are a coding agent in a terminal. The user works in a software repository. \
         The user installed the agent skills below. Each skill has a name, a description and a body.\n\n\
         Do these steps for the task of the user:\n\
         1. Read the description of each skill. Select each skill that you load for the task. \
         If no skill applies to the task, select no skill.\n\
         2. Plan the shell commands that do the task. Use the commands that the selected skills teach. \
         Write each command on one line, with all its arguments and flags.\n\
         3. If the task gives a value, use that value. If a value is not known, use a shell variable, \
         for example \"$GITHUB_SHA\".\n\n\
         Do not run the commands. Do not ask questions. Answer with one JSON object and no other text:\n\
         {\"skills\": [\"<skill name>\"], \"commands\": [\"<command>\"]}\n\
         If you select no skill, give an empty list of skills.\n",
    );
    for name in SKILLS {
        let path = skills_dir.join(name).join("SKILL.md");
        let body = std::fs::read_to_string(&path).map_err(|error| format!("read skills/{name}/SKILL.md: {error}"))?;
        let description = body
            .lines()
            .find_map(|line| line.strip_prefix("description: "))
            .ok_or_else(|| format!("skills/{name}/SKILL.md has no description"))?;
        let _ = write!(
            text,
            "\n<skill name=\"{name}\">\n<description>{description}</description>\n<body>\n{body}\n</body>\n</skill>\n"
        );
    }
    Ok(text)
}

/// One prompt, the grade of its answer, and the planned commands.
#[derive(Debug)]
pub struct Graded {
    pub prompt: Prompt,
    pub grade: Grade,
    pub commands: Vec<String>,
}

/// The grades of one run and the token counts.
#[derive(Debug, Default)]
pub struct Report {
    pub results: Vec<Graded>,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
}

impl Report {
    pub fn total(&self) -> usize {
        self.results.len()
    }

    pub fn passed(&self) -> usize {
        self.results.iter().filter(|result| result.grade.passed()).count()
    }

    /// True when the share of passed prompts reaches the pass mark.
    pub fn reaches_pass_mark(&self) -> bool {
        self.total() > 0 && self.passed() * PASS_MARK.1 >= PASS_MARK.0 * self.total()
    }

    /// The report lines: one line for each prompt, then the summary.
    pub fn lines(&self, model: &str) -> Vec<String> {
        let mut lines = Vec::new();
        for Graded {
            prompt,
            grade,
            commands,
        } in &self.results
        {
            if grade.passed() {
                lines.push(format!("pass  {}", prompt.id));
            } else {
                lines.push(format!("fail  {}", prompt.id));
                for problem in &grade.problems {
                    lines.push(format!("      {problem}"));
                }
                lines.push(format!("      planned: {commands:?}"));
            }
        }
        let count = |keep: &dyn Fn(&Graded) -> bool| self.results.iter().filter(|result| keep(result)).count();
        let positive = count(&|result| !result.prompt.is_negative());
        let negative = self.total() - positive;
        let trigger = count(&|result| result.grade.trigger);
        let positive_commands = count(&|result| !result.prompt.is_negative() && result.grade.commands);
        let negative_commands = count(&|result| result.prompt.is_negative() && result.grade.commands);
        let share = |part: usize, whole: usize| if whole == 0 { 0.0 } else { part as f64 / whole as f64 };
        lines.push(String::new());
        lines.push(format!("Model: {model}"));
        lines.push(format!("Trigger accuracy: {trigger} of {}", self.total()));
        lines.push(format!(
            "Command correctness: {positive_commands} of {positive} positive prompts, {negative_commands} of {negative} negative prompts"
        ));
        lines.push(format!(
            "Score: {} of {} ({:.2}). The pass mark is {:.2} ({} of {}).",
            self.passed(),
            self.total(),
            share(self.passed(), self.total()),
            share(PASS_MARK.0, PASS_MARK.1),
            PASS_MARK.0,
            PASS_MARK.1
        ));
        lines.push(format!(
            "Tokens: {} input, {} cache read, {} output.",
            self.input_tokens, self.cache_read_tokens, self.output_tokens
        ));
        lines
    }
}

/// Sends each prompt and grades each answer. An API error stops the run.
async fn evaluate(client: &api::Client, system: &str, prompts: &[Prompt]) -> Result<Report, String> {
    let mut report = Report::default();
    for prompt in prompts {
        let reply = client
            .ask(system, &prompt.text)
            .await
            .map_err(|error| format!("{}: {error}", prompt.id))?;
        report.input_tokens += reply.input_tokens;
        report.cache_read_tokens += reply.cache_read_tokens;
        report.output_tokens += reply.output_tokens;
        let (grade, commands) = match grade::parse_answer(&reply.text) {
            Ok(answer) => (grade::grade(prompt, &answer), answer.commands),
            Err(problem) => (Grade::unreadable(problem), Vec::new()),
        };
        report.results.push(Graded {
            prompt: prompt.clone(),
            grade,
            commands,
        });
    }
    Ok(report)
}

/// Runs the eval. `env` reads one env variable, and `out` writes one line.
pub fn run(
    root: &Path,
    args: &[&str],
    env: &dyn Fn(&str) -> Option<String>,
    out: &mut dyn FnMut(&str),
) -> Result<Outcome, String> {
    let options = parse_args(args, env(MODEL_ENV))?;
    let prompts = load_prompts(root)?;
    let Some(key) = env(KEY_ENV) else {
        let message = format!(
            "{KEY_ENV} is not set, so the skill eval skips. It checked {PROMPTS_FILE} ({} prompts) and sent nothing.",
            prompts.len()
        );
        let prefix = if env("GITHUB_ACTIONS").as_deref() == Some("true") {
            "::warning::"
        } else {
            ""
        };
        out(&format!("{prefix}{message}"));
        return Ok(Outcome::Skipped);
    };
    let system = system_prompt(&root.join("skills"))?;
    let base_url = env(BASE_URL_ENV).unwrap_or_else(|| DEFAULT_BASE_URL.to_owned());
    let client = api::Client::new(&base_url, &key, &options.model)?;
    out(&format!(
        "The skill eval sends {} prompts to {}.",
        prompts.len(),
        client.model()
    ));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("the async runtime does not start: {error}"))?;
    let report = runtime.block_on(evaluate(&client, &system, &prompts))?;
    for line in report.lines(client.model()) {
        out(&line);
    }
    if report.reaches_pass_mark() {
        out("The skill eval passed.");
        Ok(Outcome::Passed)
    } else {
        out("The skill eval failed: the score is under the pass mark. Read the failed prompts above.");
        Ok(Outcome::Failed)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
    }

    fn env_of(values: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let values: HashMap<String, String> = values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        move |name| values.get(name).cloned()
    }

    fn api_answer(skills: &[&str], commands: &[&str]) -> ResponseTemplate {
        let text = json!({"skills": skills, "commands": commands}).to_string();
        ResponseTemplate::new(200).set_body_json(json!({
            "content": [{"type": "text", "text": text}],
            "usage": {"input_tokens": 10, "cache_read_input_tokens": 100, "output_tokens": 5},
        }))
    }

    /// A correct answer for each prompt, as the fake API gives it.
    fn correct(prompt: &Prompt) -> ResponseTemplate {
        let commands: Vec<String> = prompt
            .expect
            .iter()
            .map(|expect| expect.options()[0].replace('*', "\"$GITHUB_SHA\""))
            .collect();
        let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
        let skills: Vec<&str> = prompt.skills.iter().take(1).map(String::as_str).collect();
        api_answer(&skills, &commands)
    }

    #[test]
    fn parse_args_takes_the_flag_then_the_env_then_the_default() {
        let model = |args: &[&str], env: Option<&str>| parse_args(args, env.map(str::to_owned)).map(|o| o.model);
        assert_eq!(model(&[], None), Ok(DEFAULT_MODEL.to_owned()));
        assert_eq!(model(&[], Some("claude-env")), Ok("claude-env".to_owned()));
        assert_eq!(
            model(&["--model", "claude-flag"], Some("claude-env")),
            Ok("claude-flag".to_owned())
        );
        assert_eq!(model(&["--model=claude-flag"], None), Ok("claude-flag".to_owned()));
        assert!(model(&["--model"], None).is_err());
        assert!(model(&["--threshold", "0.5"], None).is_err());
    }

    #[test]
    fn the_system_text_holds_each_skill_and_the_answer_shape() {
        let text = system_prompt(&root().join("skills")).expect("the system text");
        for name in SKILLS {
            assert!(text.contains(&format!("<skill name=\"{name}\">")), "{name}");
        }
        assert!(text.contains("<description>Fixes production errors that Mothtrap reports."));
        assert!(text.contains(r#"{"skills": ["<skill name>"], "commands": ["<command>"]}"#));
    }

    #[test]
    fn no_key_skips_and_sends_nothing() {
        let mut lines = Vec::new();
        let outcome = run(root(), &[], &env_of(&[("GITHUB_ACTIONS", "true")]), &mut |line| {
            lines.push(line.to_owned());
        });
        assert_eq!(outcome, Ok(Outcome::Skipped));
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("::warning::ANTHROPIC_API_KEY is not set"),
            "{lines:?}"
        );
    }

    /// Starts a fake API that answers each prompt of the file. `wrong` names
    /// the prompts that get a wrong answer.
    fn fake_api(runtime: &tokio::runtime::Runtime, wrong: &[&str]) -> MockServer {
        let prompts = load_prompts(root()).expect("the prompts");
        runtime.block_on(async {
            let server = MockServer::start().await;
            for prompt in &prompts {
                let answer = if wrong.contains(&prompt.id.as_str()) {
                    api_answer(&["mothtrap"], &["mothtrap issues close 1"])
                } else {
                    correct(prompt)
                };
                // serde_json escapes no character of the prompts, so the
                // body holds the prompt text as it is.
                Mock::given(method("POST"))
                    .and(path("/v1/messages"))
                    .and(body_string_contains(prompt.text.as_str()))
                    .respond_with(answer)
                    .expect(1)
                    .mount(&server)
                    .await;
            }
            server
        })
    }

    fn run_against(server: &MockServer, model: &[&str]) -> (Result<Outcome, String>, Vec<String>) {
        let uri = server.uri();
        let env = env_of(&[(KEY_ENV, "test-key-not-real"), (BASE_URL_ENV, uri.as_str())]);
        let mut lines = Vec::new();
        let outcome = run(root(), model, &env, &mut |line| lines.push(line.to_owned()));
        (outcome, lines)
    }

    #[test]
    fn correct_answers_pass_and_the_report_has_the_counts() {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let server = fake_api(&runtime, &[]);

        let (outcome, lines) = run_against(&server, &["--model", "claude-test"]);

        assert_eq!(outcome, Ok(Outcome::Passed), "{lines:#?}");
        let text = lines.join("\n");
        assert!(text.contains("Model: claude-test"), "{text}");
        assert!(text.contains("Trigger accuracy: 16 of 16"), "{text}");
        assert!(
            text.contains("Command correctness: 12 of 12 positive prompts, 4 of 4 negative prompts"),
            "{text}"
        );
        assert!(
            text.contains("Score: 16 of 16 (1.00). The pass mark is 0.83 (10 of 12)."),
            "{text}"
        );
        assert!(
            text.contains("Tokens: 160 input, 1600 cache read, 80 output."),
            "{text}"
        );
        assert!(!text.contains("test-key-not-real"), "{text}");
    }

    #[test]
    fn two_wrong_answers_of_16_pass_and_three_fail() {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let server = fake_api(&runtime, &["resolve-in-release", "negative-jest-test"]);
        let (outcome, lines) = run_against(&server, &[]);
        assert_eq!(outcome, Ok(Outcome::Passed), "14 of 16 is 0.875: {lines:#?}");

        let server = fake_api(&runtime, &["resolve-in-release", "negative-jest-test", "record-deploy"]);
        let (outcome, lines) = run_against(&server, &[]);
        assert_eq!(outcome, Ok(Outcome::Failed), "13 of 16 is 0.8125: {lines:#?}");
        let text = lines.join("\n");
        assert!(text.contains("fail  record-deploy"), "{text}");
        assert!(text.contains("does not parse"), "{text}");
        assert!(
            text.contains("trigger: loaded [\"mothtrap\"], expected no skill"),
            "{text}"
        );
    }

    #[test]
    fn an_api_error_stops_the_run() {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let server = runtime.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                    "type": "error",
                    "error": {"type": "not_found_error", "message": "model: claude-none"},
                })))
                .expect(1)
                .mount(&server)
                .await;
            server
        });

        let (outcome, _) = run_against(&server, &["--model", "claude-none"]);

        let error = outcome.expect_err("an error");
        assert!(error.starts_with("resolve-in-release: the API answered 404"), "{error}");
    }
}
