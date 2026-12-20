//! The agent skills that the binary embeds (decision D7 of docs/PLAN.md).
//!
//! `cargo xtask skills` writes the `skills/` folder of the repo from
//! `skills-src/` and the command registry. The binary embeds the same folder,
//! so the skill version always matches the CLI version.
//!
//! Each skill file ends with a marker line:
//!
//! ```text
//! <!-- mothtrap-cli-version: 0.1.0 sha256: <64 hex characters> -->
//! ```
//!
//! The hash is the SHA-256 of the file text before the marker line. A file
//! with a marker and a matching hash is a file that the CLI wrote and nobody
//! changed. `skills install` replaces only such a file, unless the user gives
//! `--force`. `skills uninstall` removes only such a file.

pub mod place;

use include_dir::{Dir, include_dir};

/// The `skills/` folder of the repo.
static EMBEDDED: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/skills");

/// The CLI version. Each embedded file has it in its marker.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The start of the marker line.
pub const MARKER_START: &str = "<!-- mothtrap-cli-version: ";
const MARKER_HASH: &str = " sha256: ";
const MARKER_END: &str = " -->";

/// One embedded skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    /// The folder name and the `name` of the frontmatter.
    pub name: String,
    /// The `description` of the frontmatter.
    pub description: String,
    /// The CLI version in the marker of `SKILL.md`.
    pub version: String,
    /// The files of the skill, `SKILL.md` first, then the others by path.
    pub files: Vec<SkillFile>,
}

/// One file of an embedded skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillFile {
    /// The path inside the skill folder with `/`, for example `references/issues.md`.
    pub path: String,
    pub content: &'static str,
}

impl Skill {
    /// The file at `path` inside the skill folder.
    pub fn file(&self, path: &str) -> Option<&SkillFile> {
        let path = path.trim_start_matches("./").replace('\\', "/");
        self.files.iter().find(|file| file.path == path)
    }
}

/// The embedded skills, sorted by name.
pub fn embedded() -> Vec<Skill> {
    let mut skills: Vec<Skill> = EMBEDDED
        .dirs()
        .filter_map(|dir| {
            let name = dir.path().file_name()?.to_str()?.to_owned();
            let mut files = Vec::new();
            collect(dir, dir.path(), &mut files);
            files.sort_by(|a, b| (a.path != "SKILL.md", &a.path).cmp(&(b.path != "SKILL.md", &b.path)));
            let skill_md = files.iter().find(|file| file.path == "SKILL.md")?.content;
            Some(Skill {
                description: frontmatter_value(skill_md, "description").unwrap_or_default(),
                version: marker(skill_md).map(|marker| marker.version).unwrap_or_default(),
                name,
                files,
            })
        })
        .collect();
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills
}

/// The embedded skill with this name.
pub fn find(name: &str) -> Option<Skill> {
    embedded().into_iter().find(|skill| skill.name == name)
}

fn collect(dir: &'static Dir<'static>, root: &std::path::Path, out: &mut Vec<SkillFile>) {
    for file in dir.files() {
        let (Ok(relative), Some(content)) = (file.path().strip_prefix(root), file.contents_utf8()) else {
            continue;
        };
        out.push(SkillFile {
            path: relative.to_string_lossy().replace('\\', "/"),
            content,
        });
    }
    for sub in dir.dirs() {
        collect(sub, root, out);
    }
}

/// The value of a top-level `key: value` line of the frontmatter.
pub fn frontmatter_value(content: &str, key: &str) -> Option<String> {
    let mut lines = content.lines();
    if lines.next()? != "---" {
        return None;
    }
    lines
        .take_while(|line| *line != "---")
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
        .map(|value| value.trim().to_owned())
}

/// Adds the marker line to `body`. The hash covers `body` with a final line
/// break.
pub fn stamp(body: &str, version: &str) -> String {
    let mut text = body.to_owned();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    let hash = sha256_hex(text.as_bytes());
    text.push_str(MARKER_START);
    text.push_str(version);
    text.push_str(MARKER_HASH);
    text.push_str(&hash);
    text.push_str(MARKER_END);
    text.push('\n');
    text
}

/// The marker of a skill file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// The CLI version that wrote the file.
    pub version: String,
    /// True when the hash matches the text before the marker: nobody changed
    /// the file after the CLI wrote it.
    pub intact: bool,
}

/// The marker on the last line of `content`, or `None` if the last line is
/// not a marker.
pub fn marker(content: &str) -> Option<Marker> {
    let trimmed = content.strip_suffix('\n').unwrap_or(content);
    let (body, line) = match trimmed.rfind('\n') {
        Some(index) => (&trimmed[..=index], &trimmed[index + 1..]),
        None => ("", trimmed),
    };
    let rest = line.strip_prefix(MARKER_START)?.strip_suffix(MARKER_END)?;
    let (version, hash) = rest.split_once(MARKER_HASH)?;
    let valid_version = !version.is_empty() && !version.contains(char::is_whitespace);
    let valid_hash = hash.len() == 64 && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if !valid_version || !valid_hash {
        return None;
    }
    Some(Marker {
        version: version.to_owned(),
        intact: sha256_hex(body.as_bytes()) == hash,
    })
}

/// The SHA-256 of `bytes` as 64 lowercase hex characters.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest
        .as_ref()
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            // A write to a String cannot fail.
            let _ = write!(text, "{byte:02x}");
            text
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamped_text_has_an_intact_marker() {
        let text = stamp("# Title\n\nBody.", "1.2.3");

        assert!(text.starts_with("# Title\n\nBody.\n<!-- mothtrap-cli-version: 1.2.3 sha256: "));
        assert!(text.ends_with(" -->\n"));
        assert_eq!(
            marker(&text),
            Some(Marker {
                version: "1.2.3".to_owned(),
                intact: true
            })
        );
    }

    #[test]
    fn an_edit_breaks_the_hash_but_keeps_the_marker() {
        let text = stamp("# Title\n", "1.2.3").replace("Title", "My title");

        assert_eq!(marker(&text).map(|marker| marker.intact), Some(false));
    }

    #[test]
    fn a_text_with_no_marker_line_at_the_end_has_no_marker() {
        assert_eq!(marker("# Title\n"), None);
        assert_eq!(marker(""), None);
        let moved = format!("{}More text.\n", stamp("# Title\n", "1.2.3"));
        assert_eq!(marker(&moved), None);
        assert_eq!(marker("<!-- mothtrap-cli-version: 1 sha256: abc -->\n"), None);
    }

    #[test]
    fn the_hash_is_the_sha_256_of_the_text() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn the_frontmatter_gives_a_value() {
        let text = "---\nname: one\ndescription: Two words.\n---\nname: body\n";

        assert_eq!(frontmatter_value(text, "description").as_deref(), Some("Two words."));
        assert_eq!(frontmatter_value(text, "license"), None);
        assert_eq!(frontmatter_value("name: one\n", "name"), None);
    }

    #[test]
    fn each_embedded_skill_has_a_description_and_the_cli_version() {
        let skills = embedded();

        assert_ne!(skills, Vec::new());
        for skill in &skills {
            assert!(!skill.description.is_empty(), "{}", skill.name);
            assert_eq!(skill.version, VERSION, "{}", skill.name);
            assert_eq!(skill.files[0].path, "SKILL.md", "{}", skill.name);
            for file in &skill.files {
                assert_eq!(
                    marker(file.content).map(|marker| marker.intact),
                    Some(true),
                    "{}/{}",
                    skill.name,
                    file.path
                );
            }
        }
    }
}
