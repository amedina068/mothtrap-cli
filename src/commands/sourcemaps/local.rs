//! The local work of `sourcemaps upload`: find the maps, match each map to
//! its JS file, check each map, and put the maps in groups.
//!
//! The rules copy the server (`services/source_maps.rs` and
//! `actions/source_maps.rs` of v0.6.0) and the parser of the ingest
//! (`ingest-core` `symbolicate::parse`, the `sourcemap` crate 9.3). A map
//! that the server refuses stops the command before the first request.

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::IgnoredAny;
use sourcemap::DecodedMap;

use crate::error::{Error, Kind};
use crate::output::ErrorItem;

/// The most files in one upload request. The server refuses more.
pub const MAX_GROUP_FILES: usize = 20;

/// The most bytes of maps in one request: 48 MiB. The server takes at most
/// 50 MiB in one request, and the margin is for the multipart headers.
pub const GROUP_BYTES: u64 = 48 * 1024 * 1024;

/// The request limit of the server, for the messages.
pub const SERVER_REQUEST_MIB: u64 = 50;

/// The prefix of a name when the user gives none: the root of each host.
pub const DEFAULT_URL_PREFIX: &str = "~/";

/// The env variable that replaces [`GROUP_BYTES`] in the tests. Only a debug
/// build reads it, so a release binary always uses 48 MiB.
pub const GROUP_BYTES_ENV: &str = "MOTHTRAP_CLI_TEST_GROUP_BYTES";

/// The longest name of a map on the server, in bytes.
const MAX_NAME_BYTES: usize = 1024;

/// The longest release version on the server, in characters.
const MAX_RELEASE_CHARS: usize = 200;

/// The bytes at the end of a JS file that the CLI reads to find the
/// `sourceMappingURL` comment.
const TAIL_BYTES: u64 = 64 * 1024;

/// The server text for a name that is not safe.
const BAD_NAME: &str = "Use a name that is relative or starts with ~/, http://, https:// or app://, with no \"..\" segment, no backslash and no control character, and at most 1024 bytes.";

/// The limits of one upload request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub files: usize,
    pub bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            files: MAX_GROUP_FILES,
            bytes: GROUP_BYTES,
        }
    }
}

impl Limits {
    /// The limits of the server. A debug build reads [`GROUP_BYTES_ENV`] for
    /// the tests.
    pub fn from_env() -> Self {
        let mut limits = Self::default();
        if cfg!(debug_assertions)
            && let Some(bytes) = std::env::var(GROUP_BYTES_ENV)
                .ok()
                .and_then(|text| text.trim().parse().ok())
        {
            limits.bytes = bytes;
        }
        limits
    }
}

/// One map to upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapFile {
    /// The map on the disk.
    pub path: PathBuf,
    /// The minified JS file of the map, when the CLI found it.
    pub js_file: Option<PathBuf>,
    /// The file name of the upload part.
    pub upload_name: String,
    /// The `url_prefix` of the request.
    pub url_prefix: String,
    /// The name that the server stores: `url_prefix` and `upload_name`.
    pub name: String,
    /// The JS file name that the server matches to the map.
    pub source_file: String,
    pub size: u64,
}

/// The maps of a scan, and a warning for each map with no JS file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub files: Vec<MapFile>,
    pub warnings: Vec<String>,
}

/// The maps of one request: the indexes in [`Scan::files`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub url_prefix: String,
    pub files: Vec<usize>,
    pub bytes: u64,
}

/// A map that the user named, before the check.
struct Found {
    path: PathBuf,
    url_prefix: String,
    js_file: Option<PathBuf>,
}

/// Refuses a release version that the server refuses (exit 20).
pub fn check_release(version: &str) -> Result<(), Error> {
    if version.is_empty() || version.chars().count() > MAX_RELEASE_CHARS || version.chars().any(char::is_control) {
        return Err(Error::new(
            Kind::Validation,
            "The release version is not valid.",
            "Give the release version that the SDK sends: 1 to 200 characters with no control character.",
        )
        .with_code("invalid_release"));
    }
    Ok(())
}

/// Finds the maps of `inputs`, matches each map to its JS file and checks
/// each map. The maps are in the order of their groups.
///
/// - A folder gives each `.map` file under it. A map in a subfolder gets
///   the subfolder in its `url_prefix`, because the server keeps only the
///   file name of an upload part.
/// - A `.map` file is a map.
/// - Another file is a JS file. Its map is `<file>.map`, else the file of
///   its `sourceMappingURL` comment.
///
/// A missing path exits 40. A map that the server refuses exits 20, with one
/// item in `errors` for each map.
pub fn scan(inputs: &[PathBuf], url_prefix: &str, limits: Limits) -> Result<Scan, Error> {
    let prefix = with_slash(url_prefix);
    let mut found = Vec::new();
    for input in inputs {
        let metadata = fs::metadata(input).map_err(|error| {
            Error::file(
                "path_not_found",
                format!("The CLI cannot read {} ({error}).", input.display()),
                "Give a folder of the build, a .map file or a JS file that exists.",
            )
        })?;
        if metadata.is_dir() {
            walk(input, &prefix, &mut found)?;
        } else if has_map_extension(input) {
            found.push(Found {
                path: input.clone(),
                url_prefix: prefix.clone(),
                js_file: None,
            });
        } else {
            let map = map_of_js(input)?;
            found.push(Found {
                path: map,
                url_prefix: prefix.clone(),
                js_file: Some(input.clone()),
            });
        }
    }

    let mut seen = HashSet::new();
    found.retain(|item| seen.insert(fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone())));
    if found.is_empty() {
        return Err(Error::file(
            "no_source_maps",
            "The CLI found no .map file in the given paths.",
            "Make the build write the source maps (build.sourcemap: 'hidden' in Vite). Then give the folder of the build.",
        ));
    }

    let mut files = Vec::with_capacity(found.len());
    let mut warnings = Vec::new();
    let mut problems = Vec::new();
    let mut names = HashSet::new();
    for item in found {
        match check(item, limits) {
            Ok(file) => {
                if !names.insert(file.name.clone()) {
                    problems.push(problem(
                        "duplicate_name",
                        &file.path,
                        &format!("another map has the same name {}", file.name),
                        "Give each map a different name, or upload the two maps in two runs.",
                    ));
                    continue;
                }
                if file.js_file.is_none() {
                    warnings.push(format!(
                        "The CLI found no JS file for {}. The server will match this map to {}.",
                        file.path.display(),
                        file.source_file
                    ));
                }
                files.push(file);
            }
            Err(item) => problems.push(item),
        }
    }
    if !problems.is_empty() {
        return Err(Error::new(
            Kind::Validation,
            format!(
                "{} source maps cannot be uploaded. The CLI sent nothing.",
                problems.len()
            ),
            "Correct or remove each map in the next items of errors. Then run the command again.",
        )
        .with_code("invalid_source_maps")
        .with_choices(problems));
    }

    files.sort_by(|a, b| (&a.url_prefix, &a.upload_name).cmp(&(&b.url_prefix, &b.upload_name)));
    Ok(Scan { files, warnings })
}

/// Puts the maps in groups. A group has one `url_prefix`, at most
/// `limits.files` maps and at most `limits.bytes` bytes. The maps keep their
/// order.
pub fn plan(files: &[MapFile], limits: Limits) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (index, file) in files.iter().enumerate() {
        match groups.last_mut() {
            Some(group)
                if group.url_prefix == file.url_prefix
                    && group.files.len() < limits.files
                    && group.bytes + file.size <= limits.bytes =>
            {
                group.files.push(index);
                group.bytes += file.size;
            }
            _ => groups.push(Group {
                url_prefix: file.url_prefix.clone(),
                files: vec![index],
                bytes: file.size,
            }),
        }
    }
    groups
}

fn has_map_extension(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "map")
}

/// Each `.map` file under `dir`, by name. A file in a subfolder gets the
/// subfolder after `prefix`. The walk does not follow a link to a folder.
fn walk(dir: &Path, prefix: &str, found: &mut Vec<Found>) -> Result<(), Error> {
    let cannot_read = |error: std::io::Error| {
        Error::file(
            "cannot_read_folder",
            format!("The CLI cannot read the folder {} ({error}).", dir.display()),
            "Check the path and its permissions.",
        )
    };
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)
        .map_err(cannot_read)?
        .collect::<Result<_, _>>()
        .map_err(cannot_read)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let kind = entry.file_type().map_err(cannot_read)?;
        if kind.is_dir() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                return Err(not_utf8(&path));
            };
            walk(&path, &format!("{prefix}{name}/"), found)?;
        } else if has_map_extension(&path) && fs::metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
            found.push(Found {
                path,
                url_prefix: prefix.to_owned(),
                js_file: None,
            });
        }
    }
    Ok(())
}

/// The map of a JS file: `<file>.map`, else the local file of the
/// `sourceMappingURL` comment. No map exits 40.
fn map_of_js(js: &Path) -> Result<PathBuf, Error> {
    let mut next_to = js.as_os_str().to_owned();
    next_to.push(".map");
    let next_to = PathBuf::from(next_to);
    if next_to.is_file() {
        return Ok(next_to);
    }
    if let Some(url) = source_mapping_url(js)
        && let Some(map) = local_map_path(js, &url)
        && map.is_file()
    {
        return Ok(map);
    }
    Err(Error::file(
        "no_source_map",
        format!(
            "The CLI found no source map for {}: no {} and no sourceMappingURL comment that names a local file.",
            js.display(),
            next_to.display()
        ),
        "Make the build write the source maps. Or give the .map file or the folder of the build.",
    ))
}

/// The URL of the last `sourceMappingURL` comment at the end of a JS file.
fn source_mapping_url(js: &Path) -> Option<String> {
    let mut file = fs::File::open(js).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL_BYTES))).ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    let tail = String::from_utf8_lossy(&tail);
    tail.lines().rev().find_map(|line| {
        let line = line.trim();
        let rest = line
            .strip_prefix("//# sourceMappingURL=")
            .or_else(|| line.strip_prefix("//@ sourceMappingURL="))?;
        rest.split_whitespace().next().map(str::to_owned)
    })
}

/// The local file of a relative `sourceMappingURL`. A data URL, a URL with a
/// scheme or an absolute path gives `None`.
fn local_map_path(js: &Path, url: &str) -> Option<PathBuf> {
    let url = url.split(['?', '#']).next().unwrap_or(url);
    if url.is_empty() || url.starts_with("data:") || url.contains("://") || url.starts_with('/') {
        return None;
    }
    Some(js.parent().unwrap_or_else(|| Path::new("")).join(url))
}

/// Reads and checks one map, and finds its JS file and its names.
fn check(item: Found, limits: Limits) -> Result<MapFile, ErrorItem> {
    let path = item.path;
    let size = fs::metadata(&path)
        .map_err(|error| {
            problem(
                "cannot_read_map",
                &path,
                &error.to_string(),
                "Check the path and its permissions.",
            )
        })?
        .len();
    if size > limits.bytes {
        return Err(problem(
            "map_too_large",
            &path,
            &format!(
                "the map has {}, and one request takes at most {} (the server takes {SERVER_REQUEST_MIB} MiB)",
                human_size(size),
                human_size(limits.bytes)
            ),
            "Split the bundle into smaller chunks, so that each map is smaller.",
        ));
    }
    let bytes = fs::read(&path).map_err(|error| {
        problem(
            "cannot_read_map",
            &path,
            &error.to_string(),
            "Check the path and its permissions.",
        )
    })?;
    let file_key = check_map(&bytes).map_err(|reason| {
        problem(
            "invalid_source_map",
            &path,
            &reason,
            "Build the map again with a bundler that writes source maps of version 3, or remove the file.",
        )
    })?;
    drop(bytes);

    let Some(map_name) = path.file_name().and_then(|name| name.to_str()).map(str::to_owned) else {
        return Err(problem(
            "invalid_name",
            &path,
            "the file name is not UTF-8",
            "Rename the map with a UTF-8 name.",
        ));
    };
    let folder = path.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
    let (js_file, upload_name) = match item.js_file {
        Some(js) => {
            let js_name = js.file_name().and_then(|name| name.to_str()).map(str::to_owned);
            match js_name {
                Some(js_name) => (Some(js), format!("{js_name}.map")),
                None => (None, map_name),
            }
        }
        None => match_js(&folder, &map_name, file_key.as_deref()),
    };

    let name = format!("{}{upload_name}", item.url_prefix);
    if let Err(reason) = check_name(&name) {
        return Err(problem(
            "invalid_name",
            &path,
            &format!("the name {name} is not valid on the server"),
            reason,
        ));
    }
    let source_file = source_file(&name, file_key.as_deref());
    Ok(MapFile {
        path,
        js_file,
        upload_name,
        url_prefix: item.url_prefix,
        name,
        source_file,
        size,
    })
}

/// The JS file of a map in `folder`, and the file name of the upload part.
///
/// - `app.js.map` matches `app.js` in the same folder.
/// - Else the `file` key of the map names the JS file in the same folder.
///   The part is then `<file>.map`, so that the server matches the map to
///   that file.
/// - Else no JS file, and the part keeps the name of the map.
fn match_js(folder: &Path, map_name: &str, file_key: Option<&str>) -> (Option<PathBuf>, String) {
    if let Some(stem) = map_name.strip_suffix(".map") {
        let js = folder.join(stem);
        if js.is_file() {
            return (Some(js), map_name.to_owned());
        }
    }
    if let Some(file) = file_key
        .and_then(|file| file.rsplit('/').next())
        .filter(|file| safe_file_name(file))
    {
        let js = folder.join(file);
        if js.is_file() {
            return (Some(js), format!("{file}.map"));
        }
    }
    (None, map_name.to_owned())
}

fn safe_file_name(file: &str) -> bool {
    !file.is_empty() && file != "." && file != ".." && !file.contains('\\') && !file.chars().any(char::is_control)
}

/// The keys of a map that the server reads.
#[derive(Deserialize)]
struct RawHeader {
    version: Option<u8>,
    file: Option<String>,
    #[serde(rename = "debugId")]
    debug_id_camel: Option<String>,
    debug_id: Option<String>,
    mappings: Option<IgnoredAny>,
    sections: Option<IgnoredAny>,
}

/// Checks a map with the rules of the server and the parser of the ingest.
/// Returns the `file` key of the map, or the reason of the refusal.
fn check_map(bytes: &[u8]) -> Result<Option<String>, String> {
    const NOT_A_SOURCE_MAP: &str = "the file is not a source map of version 3";
    let bytes = bytes.strip_prefix(b")]}'".as_slice()).unwrap_or(bytes);
    let raw: RawHeader = serde_json::from_slice(bytes).map_err(|_| NOT_A_SOURCE_MAP.to_owned())?;
    if raw.version != Some(3) || (raw.mappings.is_none() && raw.sections.is_none()) {
        return Err(NOT_A_SOURCE_MAP.to_owned());
    }
    if let Some(text) = raw.debug_id_camel.as_deref().or(raw.debug_id.as_deref())
        && !is_debug_id(text)
    {
        return Err("the debugId of the map is not a UUID".to_owned());
    }
    match sourcemap::decode_slice(bytes) {
        Ok(DecodedMap::Index(index)) => {
            index
                .flatten()
                .map_err(|error| format!("the source map parser refused the map ({error})"))?;
        }
        Ok(DecodedMap::Regular(_) | DecodedMap::Hermes(_)) => {}
        Err(error) => return Err(format!("the source map parser refused the map ({error})")),
    }
    Ok(raw.file)
}

/// True for a debug id that the server reads: 32 hex digits, with or
/// without hyphens, then an optional appendix (`ingest-core` `debug_id`).
fn is_debug_id(text: &str) -> bool {
    let hex: Vec<char> = text
        .trim()
        .chars()
        .filter(|character| *character != '-')
        .take(32)
        .collect();
    hex.len() == 32 && hex.iter().all(char::is_ascii_hexdigit)
}

/// The prefix with a slash at the end, as the server makes it. An empty
/// prefix stays empty.
fn with_slash(prefix: &str) -> String {
    if prefix.is_empty() || prefix.ends_with('/') {
        prefix.to_owned()
    } else {
        format!("{prefix}/")
    }
}

/// The name rule of the server (`services::source_maps::check_name`).
fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > MAX_NAME_BYTES || name.contains('\\') || name.chars().any(char::is_control) {
        return Err(BAD_NAME);
    }
    let path = path_of(name).ok_or(BAD_NAME)?;
    if path.is_empty()
        || path
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err(BAD_NAME);
    }
    Ok(())
}

/// The path part of a name, after `~/` or the origin of a URL. Another
/// scheme or an absolute path gives `None`.
fn path_of(name: &str) -> Option<&str> {
    if let Some(path) = name.strip_prefix("~/") {
        return Some(path);
    }
    for scheme in ["http://", "https://", "app://"] {
        if let Some(rest) = name.strip_prefix(scheme) {
            let slash = rest.find('/')?;
            return (slash > 0 || scheme == "app://").then(|| &rest[slash + 1..]);
        }
    }
    if name.contains("://") || name.starts_with('/') {
        return None;
    }
    Some(name)
}

/// The JS file name that the server matches to a map
/// (`services::source_maps::source_file`).
fn source_file(name: &str, map_file: Option<&str>) -> String {
    if let Some(stem) = name.strip_suffix(".map") {
        return stem.to_owned();
    }
    let file = map_file
        .and_then(|file| file.rsplit('/').next())
        .filter(|file| safe_file_name(file));
    match (file, name.rsplit_once('/')) {
        (Some(file), Some((folder, _))) => format!("{folder}/{file}"),
        (Some(file), None) => file.to_owned(),
        (None, _) => name.to_owned(),
    }
}

/// A size for a person: bytes, KiB or MiB.
pub fn human_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes < KIB {
        format!("{bytes} B")
    } else if bytes < MIB {
        format!("{:.1} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    }
}

fn problem(code: &str, path: &Path, reason: &str, fix: &str) -> ErrorItem {
    ErrorItem {
        code: code.to_owned(),
        message: format!("{}: {reason}.", path.display()),
        fix: fix.to_owned(),
        next: None,
    }
}

fn not_utf8(path: &Path) -> Error {
    Error::file(
        "path_not_utf8",
        format!("The folder name of {} is not UTF-8.", path.display()),
        "Rename the folder with a UTF-8 name. The folder name goes into the name of the map.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(prefix: &str, name: &str, size: u64) -> MapFile {
        MapFile {
            path: PathBuf::from(name),
            js_file: None,
            upload_name: name.to_owned(),
            url_prefix: prefix.to_owned(),
            name: format!("{prefix}{name}"),
            source_file: String::new(),
            size,
        }
    }

    fn sizes(groups: &[Group]) -> Vec<usize> {
        groups.iter().map(|group| group.files.len()).collect()
    }

    #[test]
    fn a_group_has_at_most_20_files() {
        let files: Vec<MapFile> = (0..41)
            .map(|index| file("~/", &format!("{index}.js.map"), 10))
            .collect();

        let groups = plan(&files, Limits::default());

        assert_eq!(sizes(&groups), [20, 20, 1]);
    }

    #[test]
    fn a_group_has_at_most_48_mib() {
        let mib = 1024 * 1024;
        let files = vec![
            file("~/", "a.js.map", 30 * mib),
            file("~/", "b.js.map", 18 * mib),
            file("~/", "c.js.map", 1),
            file("~/", "d.js.map", 47 * mib),
        ];

        let groups = plan(&files, Limits::default());

        assert_eq!(sizes(&groups), [2, 2]);
        assert_eq!(groups[0].bytes, GROUP_BYTES);
        assert_eq!(groups[1].bytes, 47 * mib + 1);
    }

    #[test]
    fn each_prefix_starts_a_new_group() {
        let files = vec![
            file("~/", "a.js.map", 1),
            file("~/chunks/", "b.js.map", 1),
            file("~/chunks/", "c.js.map", 1),
        ];

        let groups = plan(&files, Limits::default());

        let prefixes: Vec<&str> = groups.iter().map(|group| group.url_prefix.as_str()).collect();
        assert_eq!(prefixes, ["~/", "~/chunks/"]);
        assert_eq!(groups[1].files, [1, 2]);
    }

    #[test]
    fn the_name_rule_is_the_rule_of_the_server() {
        for name in [
            "~/app.js.map",
            "https://cdn.example.com/a/app.js.map",
            "app://bundle/app.js.map",
            "build/app.js.map",
        ] {
            assert_eq!(check_name(name), Ok(()), "{name}");
        }
        for name in [
            "",
            "~/",
            "~/a/../app.js.map",
            "~/a//app.js.map",
            "/abs/app.js.map",
            "ftp://x/app.js.map",
            "~/a\\b.js.map",
            "~/a\nb.js.map",
        ] {
            assert!(check_name(name).is_err(), "{name:?}");
        }
        assert!(check_name(&format!("~/{}", "a".repeat(1100))).is_err());
    }

    #[test]
    fn the_source_file_is_the_name_without_map_or_the_file_key() {
        assert_eq!(source_file("~/assets/app.js.map", None), "~/assets/app.js");
        assert_eq!(
            source_file("~/assets/vendor.sourcemap", Some("dist/vendor-1.js")),
            "~/assets/vendor-1.js"
        );
        assert_eq!(source_file("~/assets/x.sourcemap", None), "~/assets/x.sourcemap");
    }

    #[test]
    fn the_check_follows_the_server_and_the_parser() {
        let good = br#"{"version":3,"file":"app.js","sources":["a.ts"],"names":[],"mappings":"AAAA"}"#;
        assert_eq!(check_map(good), Ok(Some("app.js".to_owned())));
        let guarded = [b")]}'".as_slice(), good.as_slice()].concat();
        assert_eq!(check_map(&guarded), Ok(Some("app.js".to_owned())));
        let indexed = br#"{"version":3,"sections":[{"offset":{"line":0,"column":0},"map":{"version":3,"sources":["a.ts"],"names":[],"mappings":"AAAA"}}]}"#;
        assert!(check_map(indexed).is_ok());
        let with_id =
            br#"{"version":3,"sources":[],"names":[],"mappings":"","debugId":"8B0F2C1D-3E4F-45A6-B7C8-D9E0F1A2B3C4"}"#;
        assert!(check_map(with_id).is_ok());

        for bad in [
            b"{not json".as_slice(),
            br"[1,2]",
            br#"{"version":2,"sources":[],"names":[],"mappings":"AAAA"}"#,
            br#"{"version":3,"sources":[],"names":[]}"#,
            br#"{"version":3,"sources":[],"names":[],"mappings":"AAAA","debugId":"nope"}"#,
            br#"{"version":3,"sources":["a.ts"],"names":[],"mappings":"!!!!"}"#,
        ] {
            assert!(check_map(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn a_release_has_1_to_200_characters_with_no_control_character() {
        assert!(check_release("shop@2.4.1").is_ok());
        assert!(check_release(&"é".repeat(200)).is_ok());
        for bad in [String::new(), "a".repeat(201), "a\nb".to_owned()] {
            assert_eq!(check_release(&bad).expect_err("invalid").exit_code(), 20, "{bad:?}");
        }
    }

    #[test]
    fn a_relative_source_mapping_url_is_a_local_file() {
        let js = Path::new("dist/app.js");

        assert_eq!(
            local_map_path(js, "maps/app.js.map?v=1"),
            Some(PathBuf::from("dist/maps/app.js.map"))
        );
        assert_eq!(local_map_path(js, "data:application/json;base64,e30="), None);
        assert_eq!(local_map_path(js, "https://cdn.example.com/app.js.map"), None);
        assert_eq!(local_map_path(js, "/app.js.map"), None);
    }

    #[test]
    fn sizes_are_bytes_kib_or_mib() {
        assert_eq!(human_size(80), "80 B");
        assert_eq!(human_size(1536), "1.5 KiB");
        assert_eq!(human_size(GROUP_BYTES), "48.0 MiB");
    }
}
