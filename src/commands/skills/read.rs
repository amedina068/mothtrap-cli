//! `mothtrap skills read <NAME> [FILE]`: print one file of an embedded skill
//! with no install, so an agent can read the skill on demand.

use clap::Args;
use serde_json::json;

use crate::commands::Reply;
use crate::error::{Error, Kind};
use crate::registry::Meta;
use crate::skills;

/// The registry entry of `mothtrap skills read`.
pub const META: Meta = Meta {
    path: &["skills", "read"],
    examples: &[
        "mothtrap skills read mothtrap",
        "mothtrap skills read mothtrap-triage references/issues.md",
    ],
    endpoint: None,
    ability: None,
    data: "{name, file, content}",
    exit_codes: &[Kind::Usage, Kind::NotFound],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap skills read`.
#[derive(Debug, Clone, Args)]
pub struct ReadArgs {
    /// The name of the skill, for example mothtrap.
    #[arg(value_name = "NAME")]
    pub name: String,

    /// The file in the skill folder, for example references/issues.md. The default is SKILL.md.
    #[arg(value_name = "FILE", default_value = "SKILL.md")]
    pub file: String,
}

/// Runs the command. The data is `{name, file, content}`. The text is the
/// file as it is.
pub fn run(args: &ReadArgs) -> Result<Reply, Error> {
    let Some(skill) = skills::find(&args.name) else {
        let names: Vec<String> = skills::embedded().into_iter().map(|skill| skill.name).collect();
        return Err(Error::new(
            Kind::NotFound,
            format!("No embedded skill has the name {}.", args.name),
            format!("Use one of these names: {}.", names.join(", ")),
        )
        .with_code("skill_not_found")
        .with_next("mothtrap skills list"));
    };
    let Some(file) = skill.file(&args.file) else {
        let files: Vec<&str> = skill.files.iter().map(|file| file.path.as_str()).collect();
        return Err(Error::new(
            Kind::NotFound,
            format!("The skill {} has no file {}.", skill.name, args.file),
            format!("Use one of these files: {}.", files.join(", ")),
        )
        .with_code("skill_file_not_found")
        .with_next("mothtrap skills list"));
    };
    let data = json!({ "name": skill.name, "file": file.path, "content": file.content });
    let text = file.content.trim_end().to_owned();
    Ok(Reply::Text { data, text })
}
