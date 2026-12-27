//! The start of the map names of a folder, with no option from the user.
//!
//! The server matches a map to a frame by one of two names: the full URL of
//! the script, or `~/` and its path. The path in a frame is the URL path of
//! a browser script, or the absolute path of a Node script. The folder of a
//! build is often not that path, so this module reads it from the build:
//!
//! 1. A Next.js build. `static/` has the URL path `/_next/static/`, after
//!    the `assetPrefix` or the `basePath`. Node runs the files of `server/`
//!    from the folder of the build.
//! 2. A `SvelteKit` or Astro build for Node. `client/` is the root of the site.
//!    Node runs the other files from the folder of the build.
//! 3. An `index.html` with a script tag of a script in the folder. A relative
//!    URL in the tag does not count, because it does not tell the URL path of
//!    the page.
//! 4. A folder under `public/` of a project. Its URL path starts after
//!    `public/`.
//! 5. Else the folder is the root of the site: `~/`.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The start of each name: the root of each host.
const ROOT: &str = "~/";

/// The file that `next build` writes with its config.
const NEXT_MANIFEST: &str = "required-server-files.json";

/// The files in the root folder of a project.
const PROJECT_FILES: [&str; 3] = ["package.json", "composer.json", ".git"];

/// The largest `index.html` that the CLI reads.
const MAX_HTML_BYTES: u64 = 1024 * 1024;

/// How the CLI names the files of one folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The names are `prefix` and the path in the folder. With `encode`, the
    /// names of the folders and the files are URL-encoded, as Next.js does.
    Named { prefix: String, encode: bool },
    /// The output folder of `next build`.
    Next(NextBuild),
    /// A build with a browser part in `client/` and a Node part. `server` is
    /// the prefix of the folder, for example `~/srv/shop/build/`. It is
    /// `None` on Windows, because the server cannot match a Windows path.
    Node { server: Option<String> },
}

/// The names of the two parts of a Next.js build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextBuild {
    /// The prefix of `static/`, for example `~/_next/static/`.
    pub browser: String,
    /// The prefix of `server/`, for example `~/srv/shop/.next/server/`.
    /// `None` on Windows, because the server cannot match a Windows path.
    pub server: Option<String>,
}

impl Place {
    /// The place of a folder with the prefix that the user gave.
    pub fn given(prefix: &str) -> Self {
        Self::Named {
            encode: prefix.contains("/_next/"),
            prefix: with_slash(prefix),
        }
    }

    /// The place of `dir`, from the files of the build.
    pub fn find(dir: &Path) -> Self {
        let Ok(dir) = fs::canonicalize(dir) else {
            return Self::given(ROOT);
        };
        place_in_build(&dir)
            .or_else(|| html_prefix(&dir).map(|prefix| Self::given(&prefix)))
            .or_else(|| public_prefix(&dir).map(|prefix| Self::given(&prefix)))
            .unwrap_or_else(|| Self::given(ROOT))
    }

    /// The place of the folder `name` in this folder. `None` for a folder of
    /// a Next.js build with no script that a user runs, for example `cache/`,
    /// and for the server part on Windows.
    pub fn child(&self, name: &str) -> Option<Self> {
        match self {
            Self::Named { prefix, encode } => Some(Self::Named {
                prefix: format!("{prefix}{}/", segment(name, *encode)),
                encode: *encode || name == "_next",
            }),
            Self::Next(build) => match name {
                "static" => Some(Self::Named {
                    prefix: build.browser.clone(),
                    encode: true,
                }),
                "server" => build.server.clone().map(|prefix| Self::Named { prefix, encode: false }),
                _ => None,
            },
            Self::Node { .. } if name == "client" => Some(Self::given(ROOT)),
            Self::Node { server } => server.as_ref().map(|prefix| Self::Named {
                prefix: format!("{prefix}{name}/"),
                encode: false,
            }),
        }
    }

    /// The `url_prefix` of a file in this folder.
    pub fn prefix(&self) -> &str {
        match self {
            Self::Named { prefix, .. } | Self::Node { server: Some(prefix) } => prefix,
            Self::Next(_) | Self::Node { server: None } => ROOT,
        }
    }

    /// The name of the file `name` in this folder.
    pub fn file_name(&self, name: &str) -> String {
        segment(name, matches!(self, Self::Named { encode: true, .. }))
    }
}

/// The folders of a Next.js build that hold a part of the app.
pub const NEXT_PARTS: [&str; 2] = ["static", "server"];

/// The Next.js build in `dir`, if `dir` is the output folder of `next build`.
pub fn next_build(dir: &Path) -> Option<NextBuild> {
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join(NEXT_MANIFEST)).ok()?).ok()?;
    let config = &manifest["config"];
    let base = ["assetPrefix", "basePath"]
        .iter()
        .filter_map(|key| config[*key].as_str())
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    let browser = with_slash(&format!("{ROOT}{}", url_path(base).trim_matches('/')));
    Some(NextBuild {
        browser: format!("{browser}_next/static/"),
        server: node_prefix(dir).map(|prefix| format!("{prefix}server/")),
    })
}

/// The prefix of the scripts that Node runs from `dir`: `~/` and the full path.
fn node_prefix(dir: &Path) -> Option<String> {
    let folder = fs::canonicalize(dir).ok()?;
    let path = folder.to_str()?.strip_prefix('/')?;
    Some(format!("{ROOT}{path}/"))
}

/// The place of `dir` when it is the output folder of a framework.
/// `SvelteKit` writes `client/_app/` and Astro writes `client/_astro/`.
pub fn build(dir: &Path) -> Option<Place> {
    next_build(dir).map(Place::Next).or_else(|| {
        let is_node = dir.join("server").is_dir()
            && ["_app", "_astro"]
                .iter()
                .any(|name| dir.join("client").join(name).is_dir());
        is_node.then(|| Place::Node {
            server: node_prefix(dir),
        })
    })
}

/// The place of `dir` when it is the output folder of a framework or a folder
/// in one.
fn place_in_build(dir: &Path) -> Option<Place> {
    let (root, place) = dir
        .ancestors()
        .find_map(|folder| build(folder).map(|place| (folder, place)))?;
    folders(root, dir)?
        .iter()
        .try_fold(place, |place, name| place.child(name))
}

/// The prefix of `dir` from the script tags of an `index.html` in `dir` or
/// above it, up to the root of the project. A tag counts only when its
/// script is a file in `dir`.
fn html_prefix(dir: &Path) -> Option<String> {
    let above = project_root(dir).map_or(0, |root| dir.ancestors().take_while(|folder| *folder != root).count());
    dir.ancestors().take(above + 1).find_map(|folder| {
        let page = folder.join("index.html");
        if fs::metadata(&page).ok()?.len() > MAX_HTML_BYTES {
            return None;
        }
        let html = String::from_utf8_lossy(&fs::read(&page).ok()?).into_owned();
        let base = script_urls(&html).iter().find_map(|url| {
            public_path(url, |file| {
                folder.join(file).is_file() && folder.join(file).starts_with(dir)
            })
        })?;
        Some(format!("{ROOT}{base}{}", relative(folder, dir)?))
    })
}

/// The prefix of a folder in `public/`, the web root of a project.
fn public_prefix(dir: &Path) -> Option<String> {
    let root = project_root(dir)?;
    let public = dir
        .ancestors()
        .take_while(|folder| *folder != root)
        .find(|folder| folder.file_name() == Some(OsStr::new("public")))?;
    Some(format!("{ROOT}{}", relative(public, dir)?))
}

/// The nearest folder with a file of [`PROJECT_FILES`], from `dir` up.
fn project_root(dir: &Path) -> Option<&Path> {
    dir.ancestors()
        .find(|folder| PROJECT_FILES.iter().any(|file| folder.join(file).exists()))
}

/// The names of the folders from `root` to `dir`.
fn folders(root: &Path, dir: &Path) -> Option<Vec<String>> {
    dir.strip_prefix(root)
        .ok()?
        .iter()
        .map(|name| name.to_str().map(str::to_owned))
        .collect()
}

/// The path from `root` to `dir` with a slash at the end, or an empty text.
fn relative(root: &Path, dir: &Path) -> Option<String> {
    Some(folders(root, dir)?.iter().fold(String::new(), |mut path, name| {
        let _ = write!(path, "{name}/");
        path
    }))
}

/// The URLs of the scripts in the `src` and `href` attributes of a page.
fn script_urls(html: &str) -> Vec<&str> {
    ["src=", "href="]
        .iter()
        .flat_map(|attribute| html.split(attribute).skip(1))
        .filter_map(|rest| {
            let value = match rest.chars().next()? {
                quote @ ('"' | '\'') => rest[1..].split(quote).next()?,
                _ => rest.split(|end: char| end.is_whitespace() || end == '>').next()?,
            };
            let url = value.split(['?', '#']).next()?;
            is_script(url).then_some(url)
        })
        .collect()
}

/// The path of the site root in the URL of a script: the URL path before the
/// longest end of the URL that is a file of the build. `/shop/assets/a.js`
/// with the file `assets/a.js` gives `shop/`. A relative URL gives nothing.
fn public_path(url: &str, is_file: impl Fn(&str) -> bool) -> Option<String> {
    let path = url_path(url).strip_prefix('/')?;
    if path.split('/').any(|name| name == "..") {
        return None;
    }
    let starts = std::iter::once(0).chain(path.match_indices('/').map(|(slash, _)| slash + 1));
    starts
        .into_iter()
        .find(|start| is_file(&path[*start..]))
        .map(|start| path[..start].to_owned())
}

/// The path of a URL with no host. A text with no host stays as it is.
fn url_path(url: &str) -> &str {
    match url.split_once("//") {
        Some((scheme, rest)) if scheme.is_empty() || scheme.ends_with(':') => {
            rest.find('/').map_or("", |slash| &rest[slash..])
        }
        _ => url,
    }
}

/// True for the files whose frames the server looks up.
pub fn is_script(name: &str) -> bool {
    [".js", ".mjs", ".cjs", ".jsx"]
        .iter()
        .any(|extension| name.ends_with(extension))
}

/// One folder or file name in a URL path. With `encode`, each byte that
/// `encodeURIComponent` changes becomes `%XX`.
fn segment(name: &str, encode: bool) -> String {
    if !encode {
        return name.to_owned();
    }
    name.bytes().fold(String::new(), |mut text, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            text.push(char::from(byte));
        } else {
            let _ = write!(text, "%{byte:02X}");
        }
        text
    })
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

/// The folders that the CLI looks for when the user gives no path, in order.
pub const BUILD_FOLDERS: [&str; 6] = [".next", "dist", "build", "out", "public/build", ".output/public"];

/// The folders of [`BUILD_FOLDERS`] that exist in the current folder.
pub fn build_folders() -> Vec<PathBuf> {
    BUILD_FOLDERS
        .iter()
        .map(PathBuf::from)
        .filter(|folder| folder.is_dir())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_tag_gives_the_path_before_the_file_of_the_build() {
        let is_file = |file: &str| file == "assets/a.js";

        for (url, base) in [
            ("/assets/a.js", Some("")),
            ("./assets/a.js", None),
            ("assets/a.js", None),
            ("/shop/v2/assets/a.js", Some("shop/v2/")),
            ("https://cdn.example.com/shop/assets/a.js", Some("shop/")),
            ("//cdn.example.com/assets/a.js", Some("")),
            ("/src/main.js", None),
            ("../assets/a.js", None),
        ] {
            assert_eq!(public_path(url, is_file).as_deref(), base, "{url}");
        }
    }

    #[test]
    fn the_script_urls_of_a_page_can_have_quotes_or_no_quotes() {
        let html = r#"<link rel=stylesheet href="/a.css"><link href='/b.mjs'><script defer src=/c.js></script><script src="/d.js?v=1">"#;

        assert_eq!(script_urls(html), ["/c.js", "/d.js", "/b.mjs"]);
    }

    #[test]
    fn next_encodes_the_names_of_the_browser_files_only() {
        let build = Place::Next(NextBuild {
            browser: "~/_next/static/".to_owned(),
            server: Some("~/srv/.next/server/".to_owned()),
        });
        let names = |part: &str| {
            let place = build
                .child(part)
                .and_then(|place| place.child("[id]"))
                .expect("a place");
            format!("{}{}", place.prefix(), place.file_name("@a (b).js"))
        };

        assert_eq!(names("static"), "~/_next/static/%5Bid%5D/%40a%20(b).js");
        assert_eq!(names("server"), "~/srv/.next/server/[id]/@a (b).js");
        assert_eq!(build.child("cache"), None);
    }

    #[test]
    fn a_static_export_of_next_encodes_the_names_under_next() {
        let place = Place::given(ROOT).child("_next").and_then(|place| place.child("[id]"));

        assert_eq!(place.expect("a place").prefix(), "~/_next/%5Bid%5D/");
    }
}
