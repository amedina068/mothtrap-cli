//! The local work of `sourcemaps upload`: find the maps, match each map to
//! its JS file, check each map, and put the maps in groups.
//!
//! The rules copy the server (`services/source_maps.rs` and
//! `actions/source_maps.rs` of v0.6.0) and the parser of the ingest
//! (`ingest-core` `symbolicate::parse`, the `sourcemap` crate 9.3). A map
//! that the server refuses stops the command before the first request.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::IgnoredAny;
use sourcemap::DecodedMap;

use super::place::{self, NEXT_PARTS, Place, is_script};
use crate::error::{Error, Kind};
use crate::output::ErrorItem;

/// The most files in one upload request. The server refuses more.
pub const MAX_GROUP_FILES: usize = 20;

/// The most bytes of maps in one request: 48 MiB. The server takes at most
/// 50 MiB in one request, and the margin is for the multipart headers.
pub const GROUP_BYTES: u64 = 48 * 1024 * 1024;

/// The request limit of the server, for the messages.
pub const SERVER_REQUEST_MIB: u64 = 50;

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

/// The maps of a scan, the maps that the CLI does not send, a warning for
/// each map with no JS file, and the notes about the build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub files: Vec<MapFile>,
    pub skipped: Vec<Skipped>,
    pub warnings: Vec<String>,
    pub notes: Vec<String>,
}

/// A map that no error can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: Reason,
}

/// Why no error can use a map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The map is in a `node_modules` folder.
    NodeModules,
    /// The map is not the map of a script, for example `app.css.map`. The
    /// server looks up only the frames of scripts.
    NotAScript,
    /// The map has no source or no position.
    Empty,
    /// Each source is code that the bundler adds.
    BundlerRuntime,
    /// The map is in a Next.js build, and no script of the build has it.
    NoJsFile,
    /// The map is in the server part of a Next.js build on Windows. The
    /// server cannot match a Windows path.
    WindowsPath,
}

impl Reason {
    /// Each reason, in the order of the output.
    pub const ALL: [Self; 6] = [
        Self::NodeModules,
        Self::NotAScript,
        Self::Empty,
        Self::BundlerRuntime,
        Self::NoJsFile,
        Self::WindowsPath,
    ];

    /// The key in `data.skipped`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::NodeModules => "node_modules",
            Self::NotAScript => "not_a_script",
            Self::Empty => "empty",
            Self::BundlerRuntime => "bundler_runtime",
            Self::NoJsFile => "no_js_file",
            Self::WindowsPath => "windows_path",
        }
    }

    /// The text for a person, after a count.
    const fn text(self) -> &'static str {
        match self {
            Self::NodeModules => "in node_modules",
            Self::NotAScript => "not of a script",
            Self::Empty => "with no source",
            Self::BundlerRuntime => "of the bundler runtime",
            Self::NoJsFile => "with no JS file",
            Self::WindowsPath => "of server files on Windows",
        }
    }
}

/// The count of each reason that has a map, in order.
pub fn reasons(skipped: &[Skipped]) -> Vec<(Reason, usize)> {
    Reason::ALL
        .into_iter()
        .map(|reason| (reason, skipped.iter().filter(|map| map.reason == reason).count()))
        .filter(|(_, count)| *count > 0)
        .collect()
}

/// The reasons as text, for example `2 in node_modules, 1 with no source`.
pub fn reasons_text(skipped: &[Skipped]) -> String {
    let parts: Vec<String> = reasons(skipped)
        .into_iter()
        .map(|(reason, count)| format!("{count} {}", reason.text()))
        .collect();
    parts.join(", ")
}

/// The maps of one request: the indexes in [`Scan::files`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub url_prefix: String,
    pub files: Vec<usize>,
    pub bytes: u64,
}

/// A map before the check.
struct Found {
    path: PathBuf,
    /// The place of the JS file, or of the map when the CLI found no JS file.
    place: Place,
    js_file: Option<PathBuf>,
    /// True for a file that the user named. The CLI always sends it.
    named: bool,
}

/// The files of one walk.
#[derive(Default)]
struct Walked {
    /// True when the user gave the prefix of the names.
    given: bool,
    maps: Vec<(PathBuf, Place)>,
    scripts: Vec<(PathBuf, Place)>,
    skipped: Vec<Skipped>,
    /// The Next.js builds that the walk read from their root folder.
    next: Vec<PathBuf>,
    /// The other builds with a server part that the walk read.
    node: Vec<PathBuf>,
}

/// The result of the check of one map.
enum Checked {
    Send(MapFile),
    Skip(Reason),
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

/// Finds the maps of `inputs`, matches each map to its JS files and checks
/// each map. The maps are in the order of their groups.
///
/// - A folder gives each `.map` file under it. The place of a JS file gives
///   the `url_prefix` of its map, because the server keeps only the file
///   name of an upload part. With no `url_prefix`, [`Place::find`] reads the
///   prefix from the build.
/// - A `.map` file is a map.
/// - Another file is a JS file. Its map is the file of its
///   `sourceMappingURL` comment, else `<file>.map`.
///
/// A missing path exits 40. A map that the server refuses exits 20, with one
/// item in `errors` for each map.
pub fn scan(inputs: &[PathBuf], url_prefix: Option<&str>, limits: Limits) -> Result<Scan, Error> {
    let place_of = |folder: &Path| url_prefix.map_or_else(|| Place::find(folder), Place::given);
    let mut walked = Walked {
        given: url_prefix.is_some(),
        ..Walked::default()
    };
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
            walk(input, &place_of(input), &mut walked)?;
            continue;
        }
        let (path, js_file) = if has_map_extension(input) {
            (input.clone(), None)
        } else {
            (map_of_js(input)?, Some(input.clone()))
        };
        found.push(Found {
            place: place_of(folder_of(input)),
            path,
            js_file,
            named: true,
        });
    }
    let Walked {
        maps,
        scripts,
        mut skipped,
        next,
        node,
        ..
    } = walked;
    let next_with_no_browser_map: Vec<&PathBuf> = next
        .iter()
        .filter(|build| !maps.iter().any(|(map, _)| map.starts_with(build.join("static"))))
        .collect();

    // One map can serve two or more scripts. Each script gets its own name.
    let mut owners: HashMap<PathBuf, Vec<(PathBuf, Place)>> = HashMap::new();
    for (js, place) in scripts {
        if let Some(map) = find_map(&js) {
            owners.entry(real(&map)).or_default().push((js, place));
        }
    }
    for (path, place) in maps {
        match owners.remove(&real(&path)) {
            Some(scripts) => found.extend(scripts.into_iter().map(|(js, place)| Found {
                path: path.clone(),
                place,
                js_file: Some(js),
                named: false,
            })),
            None if next.iter().any(|build| path.starts_with(build)) => skipped.push(Skipped {
                path,
                reason: Reason::NoJsFile,
            }),
            None => found.push(Found {
                path,
                place,
                js_file: None,
                named: false,
            }),
        }
    }

    let mut seen = HashSet::new();
    found.retain(|item| seen.insert((real(&item.path), item.js_file.as_deref().map(real))));

    let mut files = Vec::with_capacity(found.len());
    let mut warnings = Vec::new();
    let mut problems = Vec::new();
    let mut names = HashSet::new();
    for item in found {
        let path = item.path.clone();
        match check(item, limits) {
            Ok(Checked::Skip(reason)) => skipped.push(Skipped { path, reason }),
            Ok(Checked::Send(file)) => {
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

    if files.is_empty() {
        return Err(no_maps(&skipped, !next.is_empty()));
    }
    for build in &next_with_no_browser_map {
        warnings.push(format!(
            "{} has no source map for the browser part. The errors of the browser keep their minified frames. {NEXT_FIX}",
            build.display()
        ));
    }
    let notes = next
        .iter()
        .chain(&node)
        .filter_map(|build| server_note(build, &files, url_prefix))
        .collect();
    files.sort_by(|a, b| (&a.url_prefix, &a.upload_name).cmp(&(&b.url_prefix, &b.upload_name)));
    Ok(Scan {
        files,
        skipped,
        warnings,
        notes,
    })
}

/// The option of Next.js that writes the maps of the browser part.
const NEXT_FIX: &str = "Set productionBrowserSourceMaps: true in next.config, then build again.";

/// The error of a scan with no map to send. It counts the skipped maps.
fn no_maps(skipped: &[Skipped], next: bool) -> Error {
    let message = match skipped.len() {
        0 => "The CLI found no .map file in the given paths.".to_owned(),
        1 => format!(
            "The CLI found 1 map, but no error can use it ({}).",
            reasons_text(skipped)
        ),
        count => format!(
            "The CLI found {count} maps, but no error can use them ({}).",
            reasons_text(skipped)
        ),
    };
    let fix = if next {
        NEXT_FIX
    } else {
        "For Vite, use the plugin @mothtrap/vite (server v0.12.0 or later). It sends the maps in the build and removes them, so this command is not necessary. For webpack or an older server, make the build write the source maps (devtool: 'hidden-source-map' in webpack, build.sourcemap: 'hidden' in Vite). Then give the folder of the build."
    };
    Error::file("no_source_maps", message, fix)
}

/// The note about the server part of a build. Its names hold the folder of
/// the build, so they match only an app that runs in that folder.
fn server_note(build: &Path, files: &[MapFile], url_prefix: Option<&str>) -> Option<String> {
    if url_prefix.is_some() {
        return None;
    }
    let server = place::build(build)?.child("server")?.prefix().to_owned();
    let folder = real(build);
    let name = folder.file_name()?.display();
    files.iter().any(|file| file.url_prefix.starts_with(&server)).then(|| {
        format!(
            "The maps of the server part match an app that runs from {}. If the app runs from another folder, for example /app in a container, also upload {} with --url-prefix '~/app/{name}/server/'.",
            folder.display(),
            build.join("server").display()
        )
    })
}

/// The path with no link, or the path as it is.
fn real(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The folder of a file. `app.js` gives the current folder.
fn folder_of(file: &Path) -> &Path {
    match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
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

/// Each map and each script under `dir`, by name. The walk does not follow a
/// link to a folder. It counts the maps in `node_modules`, and it reads only
/// the folders of [`NEXT_PARTS`] in a Next.js build.
fn walk(dir: &Path, place: &Place, walked: &mut Walked) -> Result<(), Error> {
    let is_next = place::next_build(dir).is_some();
    if is_next {
        walked.next.push(dir.to_path_buf());
    } else if matches!(place, Place::Node { .. }) {
        walked.node.push(dir.to_path_buf());
    }
    for entry in entries(dir)? {
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| cannot_read(dir, &error))?;
        let name = entry.file_name();
        if kind.is_dir() {
            if name == "node_modules" {
                skip_all(&path, Reason::NodeModules, &mut walked.skipped)?;
                continue;
            }
            let Some(name) = name.to_str() else {
                return Err(not_utf8(&path));
            };
            if is_next && !NEXT_PARTS.contains(&name) {
                continue;
            }
            // A build in the folder of a project has its own names.
            let child = match place::build(&path) {
                Some(build) if !walked.given => Some(build),
                _ => place.child(name),
            };
            match child {
                Some(child) => walk(&path, &child, walked)?,
                None => skip_all(&path, Reason::WindowsPath, &mut walked.skipped)?,
            }
        } else if fs::metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
            if has_map_extension(&path) {
                walked.maps.push((path, place.clone()));
            } else if name.to_str().is_some_and(is_script) {
                walked.scripts.push((path, place.clone()));
            }
        }
    }
    Ok(())
}

/// Records each map under `dir` as skipped.
fn skip_all(dir: &Path, reason: Reason, skipped: &mut Vec<Skipped>) -> Result<(), Error> {
    for entry in entries(dir)? {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            skip_all(&path, reason, skipped)?;
        } else if has_map_extension(&path) {
            skipped.push(Skipped { path, reason });
        }
    }
    Ok(())
}

/// The entries of a folder, by name.
fn entries(dir: &Path) -> Result<Vec<fs::DirEntry>, Error> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)
        .and_then(Iterator::collect)
        .map_err(|error| cannot_read(dir, &error))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    Ok(entries)
}

fn cannot_read(dir: &Path, error: &std::io::Error) -> Error {
    Error::file(
        "cannot_read_folder",
        format!("The CLI cannot read the folder {} ({error}).", dir.display()),
        "Check the path and its permissions.",
    )
}

/// The map of a JS file. No map exits 40.
fn map_of_js(js: &Path) -> Result<PathBuf, Error> {
    find_map(js).ok_or_else(|| {
        Error::file(
            "no_source_map",
            format!(
                "The CLI found no source map for {}: no {} and no sourceMappingURL comment that names a local file.",
                js.display(),
                map_next_to(js).display()
            ),
            "Make the build write the source maps. Or give the .map file or the folder of the build.",
        )
    })
}

/// The map of a JS file: the local file of its `sourceMappingURL` comment,
/// else `<file>.map`. The comment comes first, because Turbopack gives a map
/// a name that is not the name of the script.
fn find_map(js: &Path) -> Option<PathBuf> {
    source_mapping_url(js)
        .and_then(|url| {
            // A file name can have a % that is not an escape.
            [url.clone(), percent_decoded(&url)]
                .iter()
                .filter_map(|url| local_map_path(js, url))
                .find(|map| map.is_file())
        })
        .or_else(|| Some(map_next_to(js)).filter(|map| map.is_file()))
}

/// `<file>.map` in the folder of the file.
fn map_next_to(js: &Path) -> PathBuf {
    let mut map = js.as_os_str().to_owned();
    map.push(".map");
    PathBuf::from(map)
}

/// The text with each `%XX` as its byte, for example `%5Bid%5D` as `[id]`.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escape = text
            .get(index + 1..index + 3)
            .filter(|_| bytes[index] == b'%')
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        decoded.push(escape.unwrap_or(bytes[index]));
        index += if escape.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&decoded).into_owned()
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
fn check(item: Found, limits: Limits) -> Result<Checked, ErrorItem> {
    let path = item.path;
    if !item.named && item.js_file.is_none() && !can_be_a_script(&path) {
        return Ok(Checked::Skip(Reason::NotAScript));
    }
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
    let header = check_map(&bytes).map_err(|reason| {
        problem(
            "invalid_source_map",
            &path,
            &reason,
            "Build the map again with a bundler that writes source maps of version 3, or remove the file.",
        )
    })?;
    drop(bytes);
    if !item.named
        && let Some(reason) = header.useless
    {
        return Ok(Checked::Skip(reason));
    }
    let file_key = header.file;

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
    let upload_name = item.place.file_name(&upload_name);
    let url_prefix = item.place.prefix().to_owned();

    let name = format!("{url_prefix}{upload_name}");
    if let Err(reason) = check_name(&name) {
        return Err(problem(
            "invalid_name",
            &path,
            &format!("the name {name} is not valid on the server"),
            reason,
        ));
    }
    let source_file = source_file(&name, file_key.as_deref());
    Ok(Checked::Send(MapFile {
        path,
        js_file,
        upload_name,
        url_prefix,
        name,
        source_file,
        size,
    }))
}

/// False for the map of a file that is not a script, for example
/// `app.css.map` or `index.d.ts.map`. A name with no other extension, for
/// example `bundle.map`, can be the map of a script.
fn can_be_a_script(map: &Path) -> bool {
    let Some(stem) = map.file_stem().and_then(|stem| stem.to_str()) else {
        return true;
    };
    is_script(stem)
        || ![".css", ".ts", ".mts", ".cts"]
            .iter()
            .any(|extension| stem.ends_with(extension))
}

/// The facts of a valid map.
#[derive(Debug, PartialEq, Eq)]
struct Header {
    /// The `file` key.
    file: Option<String>,
    /// The reason why no error can use the map.
    useless: Option<Reason>,
}

/// The reason why no error can use a map with these positions and sources.
fn useless(map: &sourcemap::SourceMap) -> Option<Reason> {
    if map.get_token_count() == 0 || map.get_source_count() == 0 {
        return Some(Reason::Empty);
    }
    map.sources().all(is_bundler_code).then_some(Reason::BundlerRuntime)
}

/// True for a source that the bundler adds: the runtime, an external module
/// or a generated module. It is not a file of the app or of a package.
fn is_bundler_code(source: &str) -> bool {
    if source.contains('\0') || source.starts_with("turbopack:///[turbopack]/") {
        return true;
    }
    let Some((_, module)) = source
        .strip_prefix("webpack://")
        .and_then(|source| source.split_once('/'))
    else {
        return false;
    };
    module.is_empty()
        || ["webpack/", "(webpack)/", "external ", "ignored|", "?"]
            .iter()
            .any(|start| module.starts_with(start))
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
/// Returns the facts of the map, or the reason of the refusal.
fn check_map(bytes: &[u8]) -> Result<Header, String> {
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
    let refused = |error| format!("the source map parser refused the map ({error})");
    let useless = match sourcemap::decode_slice(bytes).map_err(refused)? {
        DecodedMap::Index(index) => useless(&index.flatten().map_err(refused)?),
        DecodedMap::Regular(map) => useless(&map),
        DecodedMap::Hermes(map) => useless(&map),
    };
    Ok(Header {
        file: raw.file,
        useless,
    })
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
        let header = Header {
            file: Some("app.js".to_owned()),
            useless: None,
        };
        assert_eq!(check_map(good).as_ref(), Ok(&header));
        let guarded = [b")]}'".as_slice(), good.as_slice()].concat();
        assert_eq!(check_map(&guarded).as_ref(), Ok(&header));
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
    fn a_map_of_bundler_code_only_or_with_no_source_is_useless() {
        let reason = |sources: &[&str], mappings: &str| {
            let map = serde_json::json!({"version": 3, "sources": sources, "names": [], "mappings": mappings});
            check_map(map.to_string().as_bytes()).expect("a map").useless
        };

        assert_eq!(reason(&[], ""), Some(Reason::Empty));
        assert_eq!(reason(&["a.js"], ""), Some(Reason::Empty));
        for source in [
            "webpack://_N_E/webpack/bootstrap",
            "webpack:///webpack/runtime/load script",
            "webpack://shop/external commonjs \"react\"",
            "webpack://_N_E/?5f0e",
            "turbopack:///[turbopack]/browser/runtime/base/runtime-base.ts",
            "\0rolldown/runtime.js",
        ] {
            assert_eq!(reason(&[source], "AAAA"), Some(Reason::BundlerRuntime), "{source}");
            assert_eq!(reason(&[source, "src/a.js"], "AAAA"), None, "{source}");
        }
        for source in [
            "webpack://shop/./webpack/a.js",
            "webpack/a.js",
            "turbopack:///[project]/app/page.js",
            "webpack://shop/./node_modules/react/index.js",
        ] {
            assert_eq!(reason(&[source], "AAAA"), None, "{source}");
        }
    }

    #[test]
    fn a_percent_escape_becomes_its_byte() {
        assert_eq!(percent_decoded("%5Bid%5D-a.js.map"), "[id]-a.js.map");
        assert_eq!(percent_decoded("100%.map%2"), "100%.map%2");
    }

    #[test]
    fn sizes_are_bytes_kib_or_mib() {
        assert_eq!(human_size(80), "80 B");
        assert_eq!(human_size(1536), "1.5 KiB");
        assert_eq!(human_size(GROUP_BYTES), "48.0 MiB");
    }
}
