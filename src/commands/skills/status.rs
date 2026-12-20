//! `mothtrap skills status`: compare the installed skill files with the
//! embedded files, in each agent folder of the project and of the home
//! folder. It writes nothing. `doctor` and `auth login` use the same scan.

use clap::Args;
use serde_json::{Value, json};

use super::{file_error, path_text};
use crate::commands::Reply;
use crate::error::{Error, Kind};
use crate::registry::Meta;
use crate::skills::place::{self, Agent, Entry, Location, Scope, State};
use crate::skills::{self, VERSION};

/// The registry entry of `mothtrap skills status`.
pub const META: Meta = Meta {
    path: &["skills", "status"],
    examples: &["mothtrap skills status", "mothtrap skills status --json"],
    endpoint: None,
    ability: None,
    data: "{version, state, locations[{agent, scope, dir, state}], items[{path, skill, file, agent, scope, state}]}",
    exit_codes: &[Kind::Usage, Kind::LocalFile],
    writes: false,
    needs_person: false,
};

/// The arguments of `mothtrap skills status`. The command has no flags of
/// its own. It reads each agent folder of the project and of the home folder.
#[derive(Debug, Clone, Default, Args)]
pub struct StatusArgs {}

/// The state of all the installed skills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overall {
    /// No agent folder has a skill file of the CLI.
    NotInstalled,
    /// Each installed folder is equal to the embedded skills.
    Current,
    /// A folder has a file of another version, a missing file or an old file.
    Outdated,
    /// A folder has a file that a person changed, and no outdated file.
    Modified,
}

impl Overall {
    pub fn name(self) -> &'static str {
        match self {
            Self::NotInstalled => "not_installed",
            Self::Current => "current",
            Self::Outdated => "outdated",
            Self::Modified => "modified",
        }
    }
}

/// One agent folder with skill files.
#[derive(Debug, Clone)]
pub struct Installed {
    pub location: Location,
    /// `current`, `outdated` or `modified`.
    pub state: Overall,
    pub entries: Vec<Entry>,
}

/// The result of the scan.
#[derive(Debug, Clone)]
pub struct Summary {
    pub state: Overall,
    /// The folders with one or more skill files, project folders first.
    pub installed: Vec<Installed>,
}

/// Runs the command. The data is `{version, state, locations, items}`.
pub fn run(_args: &StatusArgs) -> Result<Reply, Error> {
    let summary = summary()?;
    let locations: Vec<Value> = summary
        .installed
        .iter()
        .map(|installed| {
            json!({
                "agent": installed.location.agent.name(),
                "scope": installed.location.scope.name(),
                "dir": path_text(&installed.location.dir),
                "state": installed.state.name(),
            })
        })
        .collect();
    let items: Vec<Value> = summary
        .installed
        .iter()
        .flat_map(|installed| {
            installed.entries.iter().map(|entry| {
                json!({
                    "path": path_text(&entry.path),
                    "skill": entry.skill,
                    "file": entry.file,
                    "agent": installed.location.agent.name(),
                    "scope": installed.location.scope.name(),
                    "state": entry.state.name(),
                })
            })
        })
        .collect();
    let data = json!({
        "version": VERSION,
        "state": summary.state.name(),
        "locations": locations,
        "items": items,
    });
    let text = text(&summary);
    Ok(Reply::Text { data, text })
}

/// Scans each agent folder of the project and of the home folder.
pub fn summary() -> Result<Summary, Error> {
    let skills = skills::embedded();
    let mut installed = Vec::new();
    for location in locations()? {
        let entries = place::scan(&location, &skills).map_err(|error| file_error(&location.dir, "read", &error))?;
        if entries.iter().all(|entry| entry.state == State::Missing) {
            continue;
        }
        installed.push(Installed {
            state: folder_state(&entries),
            location,
            entries,
        });
    }
    let state = if installed.is_empty() {
        Overall::NotInstalled
    } else if installed.iter().any(|item| item.state == Overall::Outdated) {
        Overall::Outdated
    } else if installed.iter().any(|item| item.state == Overall::Modified) {
        Overall::Modified
    } else {
        Overall::Current
    };
    Ok(Summary { state, installed })
}

/// Each agent folder of the project, then each agent folder of the home
/// folder. When the project folder is the home folder, the folders count as
/// global.
fn locations() -> Result<Vec<Location>, Error> {
    let project = super::project()?;
    let home = place::home_dir();
    let mut out = Vec::new();
    if home.as_deref() != Some(project.as_path()) {
        out.extend(Agent::ALL.map(|agent| Location::new(agent, Scope::Project, &project)));
    }
    if let Some(home) = home {
        out.extend(Agent::ALL.map(|agent| Location::new(agent, Scope::Global, &home)));
    }
    Ok(out)
}

fn folder_state(entries: &[Entry]) -> Overall {
    let any = |states: &[State]| entries.iter().any(|entry| states.contains(&entry.state));
    if any(&[State::Outdated, State::Missing, State::Orphaned]) {
        Overall::Outdated
    } else if any(&[State::Modified, State::Unmanaged]) {
        Overall::Modified
    } else {
        Overall::Current
    }
}

fn text(summary: &Summary) -> String {
    if summary.state == Overall::NotInstalled {
        return "The agent skills are not installed. Run mothtrap skills install.".to_owned();
    }
    let mut lines = vec![format!(
        "The skills of mothtrap-cli {VERSION} are {}.",
        summary.state.name()
    )];
    for installed in &summary.installed {
        lines.push(format!(
            "{:<9} {:<7} {:<8} {}",
            installed.state.name(),
            installed.location.agent.name(),
            installed.location.scope.name(),
            installed.location.dir.display()
        ));
        for entry in installed.entries.iter().filter(|entry| entry.state != State::Current) {
            lines.push(format!("  {:<9} {}/{}", entry.state.name(), entry.skill, entry.file));
        }
    }
    match summary.state {
        Overall::Outdated => {
            lines.push(String::new());
            lines.push(
                "Run mothtrap skills install with the same --agent and --global flags to update them.".to_owned(),
            );
        }
        Overall::Modified => {
            lines.push(String::new());
            lines.push(
                "A person changed some files. skills install keeps them. Add --force to replace them.".to_owned(),
            );
        }
        Overall::Current | Overall::NotInstalled => {}
    }
    lines.join("\n")
}
