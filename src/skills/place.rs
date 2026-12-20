//! The agent folders of the skills, and the state of each installed file.
//!
//! | Agent | Project folder | Home folder | Read by |
//! |---|---|---|---|
//! | `claude` | `.claude/skills` | `~/.claude/skills` | Claude Code, Cursor |
//! | `agents` | `.agents/skills` | `~/.agents/skills` | Codex, Cursor, Gemini CLI and about 45 other agents |
//! | `cursor` | `.cursor/skills` | `~/.cursor/skills` | Cursor |
//!
//! The project folder is the nearest folder with `.git`, from the current
//! folder up. Without `.git`, it is the current folder.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::{Skill, marker};

/// One agent folder name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Agent {
    Claude,
    Agents,
    Cursor,
}

impl Agent {
    /// Each agent, in the order of the output.
    pub const ALL: [Self; 3] = [Self::Claude, Self::Agents, Self::Cursor];

    /// The value of `--agent`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Agents => "agents",
            Self::Cursor => "cursor",
        }
    }

    /// The skill folder under a project folder or a home folder.
    fn folder(self) -> [&'static str; 2] {
        match self {
            Self::Claude => [".claude", "skills"],
            Self::Agents => [".agents", "skills"],
            Self::Cursor => [".cursor", "skills"],
        }
    }
}

/// The project folder or the home folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Project,
    Global,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Global => "global",
        }
    }
}

/// One skill folder of one agent, for example `/repo/.claude/skills`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub agent: Agent,
    pub scope: Scope,
    pub dir: PathBuf,
}

impl Location {
    /// The skill folder of `agent` under `base`.
    pub fn new(agent: Agent, scope: Scope, base: &Path) -> Self {
        let [first, second] = agent.folder();
        Self {
            agent,
            scope,
            dir: base.join(first).join(second),
        }
    }

    /// The `skills install` command that writes this location.
    pub fn install_command(&self) -> String {
        let global = match self.scope {
            Scope::Global => " --global",
            Scope::Project => "",
        };
        format!("mothtrap skills install --agent {}{global}", self.agent.name())
    }
}

/// The home folder from the real env.
pub fn home_dir() -> Option<PathBuf> {
    home_dir_from(&|name| std::env::var_os(name))
}

/// The home folder: `HOME`, else `USERPROFILE` (Windows). A value that is not
/// an absolute path does not count.
pub fn home_dir_from(env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(|name| env(name).map(PathBuf::from))
        .find(|path| path.is_absolute())
}

/// The nearest folder with `.git`, from `cwd` up. Without one, `cwd`.
pub fn project_root(cwd: &Path) -> PathBuf {
    cwd.ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(cwd)
        .to_path_buf()
}

/// The state of one installed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The file does not exist.
    Missing,
    /// The file is equal to the embedded file.
    Current,
    /// The file has an intact marker of another version.
    Outdated,
    /// The file has a marker, but a person changed the text after it.
    Modified,
    /// The file has no marker: a person or another tool wrote it.
    Unmanaged,
    /// The file has an intact marker, but this version has no such file.
    Orphaned,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Current => "current",
            Self::Outdated => "outdated",
            Self::Modified => "modified",
            Self::Unmanaged => "unmanaged",
            Self::Orphaned => "orphaned",
        }
    }

    /// True when the CLI wrote the file and nobody changed it. Only such a
    /// file can be replaced or removed with no `--force`.
    pub fn is_ours(self) -> bool {
        matches!(self, Self::Current | Self::Outdated | Self::Orphaned)
    }
}

/// The state of a file with the bytes `installed` (or `None`) against the
/// embedded text.
pub fn state_of(installed: Option<&[u8]>, embedded: &str) -> State {
    let Some(bytes) = installed else {
        return State::Missing;
    };
    if bytes == embedded.as_bytes() {
        return State::Current;
    }
    match std::str::from_utf8(bytes).ok().and_then(marker) {
        None => State::Unmanaged,
        Some(marker) if !marker.intact => State::Modified,
        Some(_) => State::Outdated,
    }
}

/// One file of a location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub skill: String,
    /// The path inside the skill folder with `/`.
    pub file: String,
    pub state: State,
    /// The embedded text, or `None` for an orphaned file.
    pub content: Option<&'static str>,
}

/// The state of each embedded file in `location`, then the orphaned files:
/// the files in a skill folder with an intact marker that this version does
/// not have. A file of a person with no marker is not an entry.
pub fn scan(location: &Location, skills: &[Skill]) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for skill in skills {
        let skill_dir = location.dir.join(&skill.name);
        for file in &skill.files {
            let path = join(&skill_dir, &file.path);
            let installed = read_optional(&path)?;
            entries.push(Entry {
                state: state_of(installed.as_deref(), file.content),
                path,
                skill: skill.name.clone(),
                file: file.path.clone(),
                content: Some(file.content),
            });
        }
        let mut others = Vec::new();
        list_files(&skill_dir, &skill_dir, &mut others)?;
        for relative in others {
            if skill.file(&relative).is_some()
                || !Path::new(&relative)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            {
                continue;
            }
            let path = join(&skill_dir, &relative);
            let Some(bytes) = read_optional(&path)? else { continue };
            let intact = std::str::from_utf8(&bytes)
                .ok()
                .and_then(marker)
                .is_some_and(|marker| marker.intact);
            if intact {
                entries.push(Entry {
                    path,
                    skill: skill.name.clone(),
                    file: relative,
                    state: State::Orphaned,
                    content: None,
                });
            }
        }
    }
    Ok(entries)
}

/// Writes `content` to a temp file in the folder of `path`, then renames the
/// temp file to `path`. A reader never sees a half-written file. On a failure
/// the temp file goes away.
pub fn write_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = fs::write(&temp, content).and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Removes `start` and its parent folders while they are empty, up to `stop`.
/// `stop` stays.
pub fn remove_empty_dirs(start: &Path, stop: &Path) {
    let mut dir = start;
    while dir != stop && dir.starts_with(stop) {
        // remove_dir removes only an empty folder.
        if fs::remove_dir(dir).is_err() {
            return;
        }
        match dir.parent() {
            Some(parent) => dir = parent,
            None => return,
        }
    }
}

/// `base` and a path with `/`, with the separator of the system.
fn join(base: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(base.to_path_buf(), |path, part| path.join(part))
}

/// The bytes of a file, or `None` if it does not exist.
fn read_optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The files under `dir`, as paths relative to `root` with `/`. A missing
/// folder has no files.
fn list_files(dir: &Path, root: &Path, out: &mut Vec<String>) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            list_files(&path, root, out)?;
        } else if let Ok(relative) = path.strip_prefix(root) {
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    out.sort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::stamp;

    #[test]
    fn the_state_compares_the_bytes_and_the_marker() {
        let embedded = stamp("# New\n", "0.2.0");

        assert_eq!(state_of(None, &embedded), State::Missing);
        assert_eq!(state_of(Some(embedded.as_bytes()), &embedded), State::Current);
        let old = stamp("# Old\n", "0.1.0");
        assert_eq!(state_of(Some(old.as_bytes()), &embedded), State::Outdated);
        let edited = old.replace("Old", "Mine");
        assert_eq!(state_of(Some(edited.as_bytes()), &embedded), State::Modified);
        assert_eq!(state_of(Some(b"# Mine\n"), &embedded), State::Unmanaged);
        assert_eq!(state_of(Some(&[0xff, 0xfe]), &embedded), State::Unmanaged);
    }

    #[test]
    fn the_home_folder_is_home_then_userprofile() {
        let env = |home: Option<&str>, profile: Option<&str>| {
            let home = home.map(OsString::from);
            let profile = profile.map(OsString::from);
            home_dir_from(&move |name| match name {
                "HOME" => home.clone(),
                "USERPROFILE" => profile.clone(),
                _ => None,
            })
        };

        assert_eq!(env(Some("/home/ana"), Some("/other")), Some(PathBuf::from("/home/ana")));
        assert_eq!(env(Some(""), Some("/profile")), Some(PathBuf::from("/profile")));
        assert_eq!(env(Some("relative"), None), None);
        assert_eq!(env(None, None), None);
    }

    #[test]
    fn the_project_root_is_the_nearest_folder_with_git() {
        let root = tempfile::tempdir().expect("a temp dir");
        let sub = root.path().join("a").join("b");
        fs::create_dir_all(&sub).expect("sub folders");

        assert_eq!(project_root(&sub), sub);
        fs::create_dir(root.path().join(".git")).expect(".git");
        assert_eq!(project_root(&sub), root.path());
    }

    #[test]
    fn a_failed_write_leaves_no_temp_file() {
        let root = tempfile::tempdir().expect("a temp dir");
        // The target is a folder, so the rename fails.
        let target = root.path().join("SKILL.md");
        fs::create_dir(&target).expect("a folder in the way");
        fs::write(target.join("inside"), "x").expect("a file in the folder");

        assert!(write_atomic(&target, b"text").is_err());
        let names: Vec<String> = fs::read_dir(root.path())
            .expect("read")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["SKILL.md"]);
    }

    #[test]
    fn empty_folders_go_up_to_the_stop_folder() {
        let root = tempfile::tempdir().expect("a temp dir");
        let stop = root.path().join("skills");
        let deep = stop.join("one").join("references");
        fs::create_dir_all(&deep).expect("folders");

        remove_empty_dirs(&deep, &stop);

        assert!(!stop.join("one").exists());
        assert!(stop.exists());
    }
}
