//! `mothtrap skills list`, `read`, `install`, `status` and `uninstall`.
//!
//! Each test uses a temp home folder and a temp project folder. No test
//! writes to the real home folder of the computer.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tempfile::TempDir;

use mothtrap_cli::skills::{self, stamp};
use support::{Cli, Run};

const SKILLS: [&str; 3] = ["mothtrap", "mothtrap-release", "mothtrap-triage"];

/// The files of the `skills/` folder of the repo, as `(path, content)`. The
/// binary embeds the same files.
fn repo_files() -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(dir).expect("read skills/") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let relative = path.strip_prefix(root).expect("inside skills/");
                let relative = relative.to_string_lossy().replace('\\', "/");
                out.push((relative, fs::read_to_string(&path).expect("a skill file")));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("skills");
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out.sort();
    out
}

fn repo_file(path: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("skills").join(path)).expect("a skill file")
}

/// A temp project with a `.git` folder, and a temp home folder.
struct Place {
    home: TempDir,
    project: TempDir,
}

impl Place {
    fn new() -> Self {
        let project = TempDir::new().expect("a temp project");
        fs::create_dir(project.path().join(".git")).expect("a .git folder");
        Self {
            home: TempDir::new().expect("a temp home"),
            project,
        }
    }

    fn home(&self) -> &Path {
        self.home.path()
    }

    fn project(&self) -> &Path {
        self.project.path()
    }

    /// Runs the binary in the project folder with the temp home.
    fn run(&self, args: &[&str]) -> Run {
        self.run_in(self.project(), args)
    }

    fn run_in(&self, cwd: &Path, args: &[&str]) -> Run {
        Cli::new()
            .home_at(self.home())
            .cwd(cwd)
            .args(args.iter().copied())
            .run_blocking()
    }
}

/// The paths of each embedded file under an agent folder.
fn expected_paths(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = repo_files().into_iter().map(|(path, _)| dir.join(path)).collect();
    paths.sort();
    paths
}

fn paths_of(list: &Value) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = list
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| PathBuf::from(item["path"].as_str().expect("a path")))
        .collect();
    paths.sort();
    paths
}

fn assert_installed(dir: &Path) {
    for (path, content) in repo_files() {
        let file = dir.join(&path);
        let installed = fs::read_to_string(&file).unwrap_or_else(|_| panic!("{} is missing", file.display()));
        assert_eq!(installed, content, "{}", file.display());
    }
}

/// A copy of an embedded file from an older CLI version, with a valid marker.
fn older_copy(content: &str) -> String {
    let marker = content.rfind("<!-- mothtrap-cli-version:").expect("a marker");
    stamp(&format!("{}Text of an older version.\n", &content[..marker]), "0.0.1")
}

fn item<'a>(data: &'a Value, path: &Path) -> &'a Value {
    data["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["path"] == path.to_string_lossy().as_ref())
        .unwrap_or_else(|| panic!("no item {} in {data}", path.display()))
}

// ---- skills list and skills read ----

#[test]
fn list_names_each_embedded_skill_with_its_version() {
    let run = Cli::new().args(["skills", "list"]).run_blocking();

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.skills.list");
    let items = envelope["data"]["items"].as_array().expect("items");
    let names: Vec<&str> = items.iter().filter_map(|item| item["name"].as_str()).collect();
    assert_eq!(names, SKILLS);
    for item in items {
        assert_eq!(item["version"], env!("CARGO_PKG_VERSION"), "{item}");
        let description = item["description"].as_str().expect("a description");
        assert!(!description.is_empty() && description.len() <= 1024, "{item}");
        assert!(
            item["files"]
                .as_array()
                .is_some_and(|files| files.contains(&Value::from("SKILL.md"))),
            "{item}"
        );
    }
}

#[test]
fn read_prints_a_skill_with_no_install() {
    let place = Place::new();

    let run = place.run(&["skills", "read", "mothtrap"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.skills.read");
    assert_eq!(envelope["data"]["name"], "mothtrap");
    assert_eq!(envelope["data"]["file"], "SKILL.md");
    assert_eq!(envelope["data"]["content"], repo_file("mothtrap/SKILL.md").as_str());
    assert!(!place.project().join(".claude").exists(), "read writes nothing");
    assert!(!place.home().join(".claude").exists(), "read writes nothing");
}

#[test]
fn read_prints_one_reference_file() {
    let run = Cli::new()
        .args(["skills", "read", "mothtrap-triage", "references/issues.md"])
        .run_blocking();

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(
        run.json()["data"]["content"],
        repo_file("mothtrap-triage/references/issues.md").as_str()
    );
}

#[test]
fn read_of_an_unknown_skill_or_file_exits_21() {
    let run = Cli::new().args(["skills", "read", "nope"]).run_blocking();

    assert_eq!(run.code, Some(21), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["errors"][0]["code"], "skill_not_found");
    assert_eq!(envelope["errors"][0]["next"], "mothtrap skills list");

    let run = Cli::new()
        .args(["skills", "read", "mothtrap", "references/nope.md"])
        .run_blocking();
    assert_eq!(run.code, Some(21), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "skill_file_not_found");
}

// ---- skills install ----

#[test]
fn install_writes_the_claude_and_agents_folders_of_the_project_by_default() {
    let place = Place::new();
    let sub = place.project().join("src");
    fs::create_dir(&sub).expect("a sub folder");

    // The project root is the folder with .git, not the current folder.
    let run = place.run_in(&sub, &["skills", "install"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.skills.install");
    let data = &envelope["data"];
    let claude = place.project().join(".claude/skills");
    let agents = place.project().join(".agents/skills");
    assert_installed(&claude);
    assert_installed(&agents);
    assert!(!place.project().join(".cursor").exists());
    assert!(!sub.join(".claude").exists());
    assert!(!place.home().join(".claude").exists(), "no write to the home folder");
    let mut expected = expected_paths(&claude);
    expected.extend(expected_paths(&agents));
    expected.sort();
    assert_eq!(paths_of(&data["written"]), expected);
    assert_eq!(data["skipped"], Value::Array(Vec::new()));
    assert_eq!(data["dry_run"], false);
}

#[test]
fn install_writes_the_folder_of_each_agent() {
    for (agent, folder) in [
        ("claude", ".claude/skills"),
        ("agents", ".agents/skills"),
        ("codex", ".agents/skills"),
        ("cursor", ".cursor/skills"),
    ] {
        let place = Place::new();

        let run = place.run(&["skills", "install", "--agent", agent]);

        assert_eq!(run.code, Some(0), "{agent}: {run:?}");
        let dir = place.project().join(folder);
        assert_installed(&dir);
        assert_eq!(
            paths_of(&run.json()["data"]["written"]),
            expected_paths(&dir),
            "{agent}"
        );
    }
}

#[test]
fn install_all_writes_the_three_agent_folders() {
    let place = Place::new();

    let run = place.run(&["skills", "install", "--agent", "all"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    for folder in [".claude/skills", ".agents/skills", ".cursor/skills"] {
        assert_installed(&place.project().join(folder));
    }
}

#[test]
fn install_global_writes_the_home_folders() {
    let place = Place::new();

    let run = place.run(&["skills", "install", "--global", "--agent", "all"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    for folder in [".claude/skills", ".agents/skills", ".cursor/skills"] {
        assert_installed(&place.home().join(folder));
    }
    assert!(!place.project().join(".claude").exists(), "no write to the project");
}

#[test]
fn install_again_writes_nothing() {
    let place = Place::new();
    assert_eq!(place.run(&["skills", "install", "--agent", "claude"]).code, Some(0));

    let run = place.run(&["skills", "install", "--agent", "claude"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(data["written"], Value::Array(Vec::new()));
    let skipped = data["skipped"].as_array().expect("skipped");
    assert_eq!(skipped.len(), repo_files().len());
    assert!(skipped.iter().all(|item| item["reason"] == "current"), "{data}");
}

#[cfg(unix)]
#[test]
fn install_replaces_a_file_with_a_temp_file_and_a_rename() {
    let place = Place::new();
    let dir = place.project().join(".claude/skills/mothtrap");
    fs::create_dir_all(&dir).expect("the skill folder");
    let file = dir.join("SKILL.md");
    let old = older_copy(&repo_file("mothtrap/SKILL.md"));
    fs::write(&file, &old).expect("the old file");
    // A hard link keeps the old inode. A write in place changes the content of
    // the link too. A rename gives the path a new inode and keeps the link.
    let link = place.project().join("old-skill.md");
    fs::hard_link(&file, &link).expect("a hard link");

    let run = place.run(&["skills", "install", "--agent", "claude"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(fs::read_to_string(&link).expect("the link"), old);
    assert_installed(&place.project().join(".claude/skills"));
    let leftovers: Vec<String> = fs::read_dir(&dir)
        .expect("read the skill folder")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| Path::new(name).extension().is_some_and(|ext| ext == "tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn install_replaces_a_marked_file_of_an_older_version() {
    let place = Place::new();
    let dir = place.project().join(".claude/skills");
    let file = dir.join("mothtrap-triage/SKILL.md");
    fs::create_dir_all(file.parent().expect("a parent")).expect("the skill folder");
    let current = repo_file("mothtrap-triage/SKILL.md");
    fs::write(&file, older_copy(&current)).expect("the old file");
    // A reference file that an older version wrote and this version does not have.
    let orphan = dir.join("mothtrap-triage/references/old.md");
    fs::create_dir_all(orphan.parent().expect("a parent")).expect("references");
    fs::write(&orphan, stamp("# Old\n", "0.0.1")).expect("the orphan");

    let run = place.run(&["skills", "install", "--agent", "claude"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(fs::read_to_string(&file).expect("the new file"), current);
    assert!(!orphan.exists(), "the old marked file is gone");
    let data = &run.json()["data"];
    assert!(paths_of(&data["written"]).contains(&file), "{data}");
    assert_eq!(paths_of(&data["removed"]), [orphan]);
}

#[test]
fn install_keeps_a_file_that_a_person_changed() {
    let place = Place::new();
    assert_eq!(place.run(&["skills", "install", "--agent", "claude"]).code, Some(0));
    let dir = place.project().join(".claude/skills");
    // A person edits a marked file: the hash in the marker no longer matches.
    let edited = dir.join("mothtrap/SKILL.md");
    let text = fs::read_to_string(&edited)
        .expect("the file")
        .replacen("# ", "# My notes. ", 1);
    fs::write(&edited, &text).expect("the edit");
    // A person writes a file with no marker.
    let own = dir.join("mothtrap-release/SKILL.md");
    fs::write(
        &own,
        "---\nname: mothtrap-release\ndescription: Mine.\n---\nMy own skill.\n",
    )
    .expect("the file");
    // An older version must be replaced in the same run.
    let triage = dir.join("mothtrap-triage/SKILL.md");
    let current = fs::read_to_string(&triage).expect("the file");
    fs::write(&triage, older_copy(&current)).expect("the old file");

    let run = place.run(&["skills", "install", "--agent", "claude"]);

    assert_eq!(run.code, Some(3), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["errors"][0]["code"], "skill_file_changed");
    assert!(
        envelope["errors"][0]["fix"]
            .as_str()
            .is_some_and(|fix| fix.contains("--force")),
        "{envelope}"
    );
    assert_eq!(fs::read_to_string(&edited).expect("the file"), text);
    assert!(fs::read_to_string(&own).expect("the file").contains("My own skill."));
    assert_eq!(fs::read_to_string(&triage).expect("the file"), current);
    let skipped = envelope["data"]["skipped"].as_array().expect("skipped");
    let reason = |path: &Path| {
        skipped
            .iter()
            .find(|item| item["path"] == path.to_string_lossy().as_ref())
            .map(|item| item["reason"].clone())
    };
    assert_eq!(reason(&edited), Some(Value::from("modified")));
    assert_eq!(reason(&own), Some(Value::from("unmanaged")));

    let run = place.run(&["skills", "install", "--agent", "claude", "--force"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_installed(&dir);
}

#[test]
fn install_dry_run_lists_the_paths_and_writes_nothing() {
    let place = Place::new();

    let run = place.run(&["skills", "install", "--dry-run", "--agent", "claude"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(data["dry_run"], true);
    let dir = place.project().join(".claude/skills");
    assert_eq!(paths_of(&data["written"]), expected_paths(&dir));
    assert!(!place.project().join(".claude").exists(), "a dry run writes nothing");
}

#[test]
fn install_global_with_no_home_folder_exits_40() {
    let place = Place::new();

    let run = Cli::new()
        .home_at(place.home())
        .cwd(place.project())
        .env("HOME", "")
        .env("USERPROFILE", "")
        .args(["skills", "install", "--global"])
        .run_blocking();

    assert_eq!(run.code, Some(40), "{run:?}");
    assert_eq!(run.json()["errors"][0]["code"], "no_home_folder");
}

// ---- skills status ----

#[test]
fn status_with_nothing_installed_is_not_installed() {
    let place = Place::new();

    let run = place.run(&["skills", "status"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.skills.status");
    let data = &envelope["data"];
    assert_eq!(data["state"], "not_installed");
    assert_eq!(data["items"], Value::Array(Vec::new()));
    assert_eq!(data["locations"], Value::Array(Vec::new()));
    assert_eq!(data["version"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn status_after_install_is_current_and_names_the_folder() {
    let place = Place::new();
    assert_eq!(place.run(&["skills", "install", "--agent", "claude"]).code, Some(0));
    assert_eq!(
        place.run(&["skills", "install", "--global", "--agent", "agents"]).code,
        Some(0)
    );

    let run = place.run(&["skills", "status"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(data["state"], "current");
    let locations = data["locations"].as_array().expect("locations");
    assert_eq!(locations.len(), 2, "{data}");
    let claude = place.project().join(".claude/skills");
    let agents = place.home().join(".agents/skills");
    assert!(
        locations
            .iter()
            .any(|location| location["dir"] == claude.to_string_lossy().as_ref()
                && location["agent"] == "claude"
                && location["scope"] == "project"
                && location["state"] == "current"),
        "{data}"
    );
    assert!(
        locations
            .iter()
            .any(|location| location["dir"] == agents.to_string_lossy().as_ref()
                && location["agent"] == "agents"
                && location["scope"] == "global"),
        "{data}"
    );
    assert_eq!(item(data, &claude.join("mothtrap/SKILL.md"))["state"], "current");
}

#[test]
fn status_reports_an_outdated_a_missing_and_a_modified_file() {
    let place = Place::new();
    assert_eq!(place.run(&["skills", "install", "--agent", "claude"]).code, Some(0));
    let dir = place.project().join(".claude/skills");
    let old = dir.join("mothtrap/SKILL.md");
    let current = fs::read_to_string(&old).expect("the file");
    fs::write(&old, older_copy(&current)).expect("the old file");
    let missing = dir.join("mothtrap-triage/references/issues.md");
    fs::remove_file(&missing).expect("remove one file");
    let modified = dir.join("mothtrap-release/SKILL.md");
    let text = fs::read_to_string(&modified).expect("the file");
    fs::write(&modified, text.replacen("# ", "# Edited. ", 1)).expect("the edit");

    let run = place.run(&["skills", "status"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(data["state"], "outdated");
    assert_eq!(item(data, &old)["state"], "outdated");
    assert_eq!(item(data, &old)["skill"], "mothtrap");
    assert_eq!(item(data, &missing)["state"], "missing");
    assert_eq!(item(data, &modified)["state"], "modified");
}

// ---- skills uninstall ----

#[test]
fn uninstall_removes_only_the_marked_files() {
    let place = Place::new();
    assert_eq!(place.run(&["skills", "install"]).code, Some(0));
    let dir = place.project().join(".claude/skills");
    let modified = dir.join("mothtrap/SKILL.md");
    let text = fs::read_to_string(&modified)
        .expect("the file")
        .replacen("# ", "# Mine. ", 1);
    fs::write(&modified, &text).expect("the edit");
    let own = dir.join("mothtrap-triage/notes.md");
    fs::write(&own, "My notes.\n").expect("my file");
    let other_skill = dir.join("other/SKILL.md");
    fs::create_dir_all(other_skill.parent().expect("a parent")).expect("another skill");
    fs::write(&other_skill, "---\nname: other\ndescription: Other.\n---\n").expect("another skill");

    let run = place.run(&["skills", "uninstall"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.skills.uninstall");
    let data = &envelope["data"];
    assert_eq!(fs::read_to_string(&modified).expect("kept"), text);
    assert!(own.exists(), "the file of a person stays");
    assert!(other_skill.exists(), "another skill stays");
    assert_eq!(item(data, &modified)["state"], "modified");
    let removed = dir.join("mothtrap-release/SKILL.md");
    assert_eq!(item(data, &removed)["state"], "removed");
    assert!(!removed.exists());
    assert!(!dir.join("mothtrap-release").exists(), "an empty skill folder goes too");
    assert!(
        dir.join("mothtrap-triage").exists(),
        "a folder with a file of a person stays"
    );
    assert!(!place.project().join(".agents/skills/mothtrap").exists());
}

#[test]
fn uninstall_global_leaves_the_project() {
    let place = Place::new();
    assert_eq!(place.run(&["skills", "install", "--agent", "claude"]).code, Some(0));
    assert_eq!(
        place.run(&["skills", "install", "--agent", "claude", "--global"]).code,
        Some(0)
    );

    let run = place.run(&["skills", "uninstall", "--global"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(!place.home().join(".claude/skills/mothtrap").exists());
    assert_installed(&place.project().join(".claude/skills"));
}

#[test]
fn uninstall_with_nothing_installed_changes_nothing() {
    let place = Place::new();

    let run = place.run(&["skills", "uninstall"]);

    assert_eq!(run.code, Some(0), "{run:?}");
    assert_eq!(run.json()["data"]["items"], Value::Array(Vec::new()));
}

// ---- the embedded files ----

#[test]
fn the_binary_embeds_the_skills_folder_of_the_repo() {
    let mut embedded: Vec<(String, String)> = skills::embedded()
        .iter()
        .flat_map(|skill| {
            skill
                .files
                .iter()
                .map(|file| (format!("{}/{}", skill.name, file.path), file.content.to_owned()))
        })
        .collect();
    embedded.sort();

    assert_eq!(embedded, repo_files());
}
