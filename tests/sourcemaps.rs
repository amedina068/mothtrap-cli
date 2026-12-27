//! `mothtrap sourcemaps upload` and `mothtrap sourcemaps list` against a fake
//! Mothtrap server.

mod support;

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;
use wiremock::matchers::{bearer_token, header_regex, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use support::{Cli, TOKEN};

const UPLOAD_PATH: &str = "/api/v1/projects/3/source-maps";

/// A valid source map of version 3 for the minified file `file`.
fn map(file: &str) -> String {
    format!(r#"{{"version":3,"file":"{file}","sources":["../src/{file}.ts"],"names":[],"mappings":"AAAA"}}"#)
}

/// Writes `name` with `content` under `dir`, with the parent folders.
fn write(dir: &Path, name: &str, content: &str) {
    let file = dir.join(name);
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).expect("the folder");
    }
    fs::write(file, content).expect("the file");
}

/// Writes a JS file and its map, for example `app.js` and `app.js.map`.
fn write_pair(dir: &Path, js: &str) {
    write(dir, js, "console.log(1);\n");
    let file = Path::new(js).file_name().and_then(|name| name.to_str()).unwrap_or(js);
    write(dir, &format!("{js}.map"), &map(file));
}

/// The text fields and the file names of a multipart body.
#[derive(Debug, Default, PartialEq, Eq)]
struct Form {
    fields: Vec<(String, String)>,
    files: Vec<(String, String)>,
}

/// Reads the parts of a multipart body. The test maps are small JSON text,
/// so the body is UTF-8.
fn form(request: &Request) -> Form {
    let content_type = request
        .headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let boundary = content_type
        .split("boundary=")
        .nth(1)
        .expect("a multipart boundary")
        .trim_matches('"')
        .to_owned();
    let body = String::from_utf8_lossy(&request.body).into_owned();
    let mut parsed = Form::default();
    for part in body.split(&format!("--{boundary}")) {
        let Some((head, content)) = part.split_once("\r\n\r\n") else {
            continue;
        };
        let content = content.strip_suffix("\r\n").unwrap_or(content).to_owned();
        let Some(name) = attribute(head, "name") else {
            continue;
        };
        match attribute(head, "filename") {
            Some(file) => parsed.files.push((name, file)),
            None => parsed.fields.push((name, content)),
        }
    }
    parsed
}

fn attribute(head: &str, key: &str) -> Option<String> {
    let marker = format!("; {key}=\"");
    let start = head.find(&marker)? + marker.len();
    let end = head[start..].find('"')?;
    Some(head[start..start + end].to_owned())
}

/// Answers an upload like the server: `201` with the release and one stored
/// map for each file part, by name.
struct Stores;

impl Respond for Stores {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let form = form(request);
        let field = |key: &str| {
            form.fields
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        let prefix = field("url_prefix");
        let mut files: Vec<Value> = form
            .files
            .iter()
            .enumerate()
            .map(|(index, (_, file))| {
                let name = format!("{prefix}{file}");
                json!({
                    "id": 100 + index,
                    "name": name,
                    "source_file": name.strip_suffix(".map").unwrap_or(&name),
                    "debug_id": null,
                    "sha256": "0".repeat(64),
                    "size": 80,
                    "last_used_at": null,
                    "created_at": "2026-12-19T10:00:00Z",
                    "updated_at": "2026-12-19T10:00:00Z",
                })
            })
            .collect();
        files.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        ResponseTemplate::new(201).set_body_json(json!({
            "data": {"release": {"id": 8, "version": field("release")}, "files": files}
        }))
    }
}

async fn mount_store(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path(UPLOAD_PATH))
        .and(bearer_token(TOKEN))
        .respond_with(Stores)
        .mount(server)
        .await;
}

async fn uploads(server: &MockServer) -> Vec<Form> {
    server
        .received_requests()
        .await
        .expect("the requests")
        .iter()
        .filter(|request| request.method.as_str() == "POST" && request.url.path() == UPLOAD_PATH)
        .map(form)
        .collect()
}

async fn request_count(server: &MockServer) -> usize {
    server.received_requests().await.expect("the requests").len()
}

fn upload(dir: &Path, extra: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = ["sourcemaps", "upload"].iter().map(|arg| (*arg).to_owned()).collect();
    args.push(dir.display().to_string());
    args.extend(
        ["--release", "shop@2.4.1", "--project", "3", "--json"]
            .iter()
            .map(|arg| (*arg).to_owned()),
    );
    args.extend(extra.iter().map(|arg| (*arg).to_owned()));
    args
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|item| item[key].as_str().map(str::to_owned))
        .collect()
}

// ---- sourcemaps upload ----

#[tokio::test]
async fn upload_sends_the_release_the_prefix_and_each_map_as_files() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "app-3f9c.js");
    write_pair(dir.path(), "vendor-1a2b.js");

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &["--url-prefix", "~/build/assets/"]))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let sent = uploads(&server).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].fields,
        [
            ("release".to_owned(), "shop@2.4.1".to_owned()),
            ("url_prefix".to_owned(), "~/build/assets/".to_owned())
        ]
    );
    assert_eq!(
        sent[0].files,
        [
            ("files[]".to_owned(), "app-3f9c.js.map".to_owned()),
            ("files[]".to_owned(), "vendor-1a2b.js.map".to_owned())
        ]
    );
    let requests = server.received_requests().await.expect("the requests");
    let content_type = requests[0]
        .headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert!(content_type.starts_with("multipart/form-data"), "{content_type}");

    let envelope = run.json();
    assert_eq!(envelope["command"], "client.sourcemaps.upload");
    let data = &envelope["data"];
    assert_eq!(data["release"], json!({"id": 8, "version": "shop@2.4.1"}));
    assert_eq!(data["dry_run"], false);
    let file = &data["files"][0];
    assert_eq!(file["name"], "~/build/assets/app-3f9c.js.map");
    assert_eq!(file["source_file"], "~/build/assets/app-3f9c.js");
    assert_eq!(file["status"], "uploaded");
    assert_eq!(file["group"], 1);
    assert_eq!(file["deleted"], false);
    assert_eq!(file["map"]["id"], 100);
    assert!(
        file["js_file"].as_str().is_some_and(|js| js.ends_with("app-3f9c.js")),
        "{file}"
    );
    assert_eq!(data["groups"][0]["status"], "uploaded");
    assert_eq!(data["groups"][0]["files"], 2);
    assert!(dir.path().join("app-3f9c.js.map").exists(), "no --delete-after");
}

#[tokio::test]
async fn upload_sends_at_most_20_files_in_one_request() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    for index in 0..21 {
        write_pair(dir.path(), &format!("chunk-{index:02}.js"));
    }

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &[]))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let sent = uploads(&server).await;
    let sizes: Vec<usize> = sent.iter().map(|form| form.files.len()).collect();
    assert_eq!(sizes, [20, 1]);
    assert_eq!(run.json()["data"]["groups"].as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn upload_starts_a_new_group_at_the_byte_limit() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    for index in 0..5 {
        write_pair(dir.path(), &format!("c{index}.js"));
    }
    let size = map("c0.js").len();

    // The seam lowers the 48 MiB limit, so two maps fill one group.
    let run = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_CLI_TEST_GROUP_BYTES", &(size * 2 + 1).to_string())
        .args(upload(dir.path(), &[]))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let sizes: Vec<usize> = uploads(&server).await.iter().map(|form| form.files.len()).collect();
    assert_eq!(sizes, [2, 2, 1]);
}

#[tokio::test]
async fn upload_gives_each_subfolder_its_own_prefix() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "app.js");
    write_pair(dir.path(), "chunks/lazy.js");

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &["--url-prefix", "~/assets"]))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let sent = uploads(&server).await;
    let prefixes: Vec<&str> = sent
        .iter()
        .flat_map(|form| form.fields.iter())
        .filter(|(name, _)| name == "url_prefix")
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(prefixes, ["~/assets/", "~/assets/chunks/"]);
    assert_eq!(
        strings(&run.json()["data"]["files"], "name"),
        ["~/assets/app.js.map", "~/assets/chunks/lazy.js.map"]
    );
}

#[tokio::test]
async fn upload_matches_a_js_file_to_its_map_and_names_the_map_after_it() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    write(
        dir.path(),
        "bundle.js",
        "console.log(1);\n//# sourceMappingURL=maps/bundle.map\n",
    );
    write(dir.path(), "maps/bundle.map", &map("bundle.js"));
    let js = dir.path().join("bundle.js").display().to_string();

    let run = Cli::new()
        .server(&server.uri())
        .args([
            "sourcemaps",
            "upload",
            &js,
            "--release",
            "shop@2.4.1",
            "--project",
            "3",
            "--json",
        ])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let sent = uploads(&server).await;
    assert_eq!(sent[0].files, [("files[]".to_owned(), "bundle.js.map".to_owned())]);
    let file = &run.json()["data"]["files"][0];
    assert_eq!(file["name"], "~/bundle.js.map");
    assert_eq!(file["source_file"], "~/bundle.js");
    assert!(
        file["path"].as_str().is_some_and(|map| map.ends_with("bundle.map")),
        "{file}"
    );
}

#[tokio::test]
async fn upload_warns_about_a_map_with_no_js_file() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    write(dir.path(), "orphan.js.map", &map("orphan.js"));

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &[]))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(run.stderr.contains("orphan.js.map"), "{}", run.stderr);
    assert!(run.stderr.contains("~/orphan.js"), "{}", run.stderr);
    assert_eq!(run.json()["data"]["files"][0]["js_file"], Value::Null);
}

#[tokio::test]
async fn dry_run_gives_the_groups_the_files_and_the_sizes_and_sends_nothing() {
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "app.js");
    write_pair(dir.path(), "chunks/lazy.js");
    let size = map("app.js").len();
    let lazy_size = map("lazy.js").len();

    // No URL and no token: a dry run needs neither.
    let json = Cli::new()
        .args(upload(dir.path(), &["--dry-run", "--delete-after"]))
        .run()
        .await;

    assert_eq!(json.code, Some(0), "{json:?}");
    let data = &json.json()["data"];
    assert_eq!(data["dry_run"], true);
    assert_eq!(data["release"], json!({"id": null, "version": "shop@2.4.1"}));
    assert_eq!(strings(&data["files"], "status"), ["planned", "planned"]);
    assert_eq!(data["files"][0]["size"], size);
    assert_eq!(data["files"][0]["deleted"], false);
    assert_eq!(
        data["groups"],
        json!([
            {"group": 1, "url_prefix": "~/", "files": 1, "bytes": size, "status": "planned", "error": null},
            {"group": 2, "url_prefix": "~/chunks/", "files": 1, "bytes": lazy_size, "status": "planned", "error": null},
        ])
    );
    assert!(dir.path().join("app.js.map").exists(), "a dry run deletes nothing");
}

#[tokio::test]
async fn delete_after_removes_the_maps_of_a_201_group_and_a_failed_group_keeps_its_files() {
    let server = MockServer::start().await;
    // The first request gets 201, the second gets 422.
    Mock::given(method("POST"))
        .and(path(UPLOAD_PATH))
        .respond_with(Stores)
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(UPLOAD_PATH))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "message": "The upload puts the project over its limit of 1024 MB of source maps.",
            "errors": {"files": ["The upload puts the project over its limit of 1024 MB of source maps."]},
        })))
        .with_priority(2)
        .mount(&server)
        .await;
    let dir = TempDir::new().expect("a temp dir");
    for name in ["a.js", "b.js", "c.js", "d.js"] {
        write_pair(dir.path(), name);
    }
    let size = map("a.js").len();

    let run = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_CLI_TEST_GROUP_BYTES", &(size * 2).to_string())
        .args(upload(dir.path(), &["--delete-after"]))
        .run()
        .await;

    assert_eq!(run.code, Some(20), "{run:?}");
    for name in ["a.js.map", "b.js.map"] {
        assert!(!dir.path().join(name).exists(), "{name} goes after the 201");
    }
    for name in ["c.js.map", "d.js.map", "a.js", "b.js", "c.js", "d.js"] {
        assert!(dir.path().join(name).exists(), "{name} stays");
    }
    let envelope = run.json();
    assert_eq!(envelope["ok"], false);
    let data = &envelope["data"];
    assert_eq!(strings(&data["groups"], "status"), ["uploaded", "failed"]);
    assert_eq!(data["groups"][1]["error"], "validation_failed");
    assert_eq!(
        strings(&data["files"], "status"),
        ["uploaded", "uploaded", "failed", "failed"]
    );
    let deleted: Vec<bool> = data["files"]
        .as_array()
        .expect("files")
        .iter()
        .filter_map(|file| file["deleted"].as_bool())
        .collect();
    assert_eq!(deleted, [true, true, false, false]);
    assert!(
        envelope["errors"][0]["message"]
            .as_str()
            .is_some_and(|text| text.starts_with("Group 2")),
        "{envelope}"
    );
}

#[tokio::test]
async fn an_error_that_is_not_a_group_error_stops_the_next_groups() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(UPLOAD_PATH))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({"message": "Unauthenticated."})))
        .mount(&server)
        .await;
    let dir = TempDir::new().expect("a temp dir");
    for name in ["a.js", "b.js"] {
        write_pair(dir.path(), name);
    }
    let size = map("a.js").len();

    let run = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_CLI_TEST_GROUP_BYTES", &size.to_string())
        .args(upload(dir.path(), &["--delete-after"]))
        .run()
        .await;

    assert_eq!(run.code, Some(11), "{run:?}");
    assert_eq!(request_count(&server).await, 1);
    let data = &run.json()["data"];
    assert_eq!(strings(&data["groups"], "status"), ["failed", "not_sent"]);
    assert_eq!(strings(&data["files"], "status"), ["failed", "not_sent"]);
    assert!(dir.path().join("a.js.map").exists());
    assert!(dir.path().join("b.js.map").exists());
}

#[tokio::test]
async fn a_413_names_the_request_limit_and_the_fix() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(UPLOAD_PATH))
        .respond_with(
            ResponseTemplate::new(413)
                .set_body_raw("<html><body>413 Request Entity Too Large</body></html>", "text/html"),
        )
        .mount(&server)
        .await;
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "app.js");

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &["--delete-after"]))
        .run()
        .await;

    assert_eq!(run.code, Some(20), "{run:?}");
    let envelope = run.json();
    let error = &envelope["errors"][0];
    assert_eq!(error["code"], "request_too_large");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(message.contains("413"), "{message}");
    assert!(message.contains("50 MiB"), "{message}");
    let fix = error["fix"].as_str().unwrap_or_default();
    assert!(fix.contains("client_max_body_size"), "{fix}");
    assert!(dir.path().join("app.js.map").exists(), "a failed group keeps its files");
}

#[tokio::test]
async fn a_map_that_is_not_valid_stops_the_upload_before_any_request() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "good.js");
    write(dir.path(), "notjson.js.map", "{not json");
    write(
        dir.path(),
        "version2.js.map",
        r#"{"version":2,"sources":[],"names":[],"mappings":"AAAA"}"#,
    );
    write(
        dir.path(),
        "debugid.js.map",
        r#"{"version":3,"sources":[],"names":[],"mappings":"AAAA","debugId":"nope"}"#,
    );
    write(
        dir.path(),
        "mappings.js.map",
        r#"{"version":3,"sources":["a.ts"],"names":[],"mappings":"!!!!"}"#,
    );

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &[]))
        .run()
        .await;

    assert_eq!(run.code, Some(20), "{run:?}");
    assert_eq!(request_count(&server).await, 0);
    let envelope = run.json();
    assert_eq!(envelope["errors"][0]["code"], "invalid_source_maps");
    let bad: Vec<String> = envelope["errors"]
        .as_array()
        .expect("errors")
        .iter()
        .skip(1)
        .map(|item| {
            assert_eq!(item["code"], "invalid_source_map");
            item["message"].as_str().unwrap_or_default().to_owned()
        })
        .collect();
    assert_eq!(bad.len(), 4, "{bad:?}");
    for name in ["debugid.js.map", "mappings.js.map", "notjson.js.map", "version2.js.map"] {
        assert!(bad.iter().any(|message| message.contains(name)), "{name}: {bad:?}");
    }
}

#[tokio::test]
async fn a_map_over_the_request_limit_stops_the_upload() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "app.js");

    let run = Cli::new()
        .server(&server.uri())
        .env("MOTHTRAP_CLI_TEST_GROUP_BYTES", "10")
        .args(upload(dir.path(), &[]))
        .run()
        .await;

    assert_eq!(run.code, Some(20), "{run:?}");
    assert_eq!(run.json()["errors"][1]["code"], "map_too_large");
    assert_eq!(request_count(&server).await, 0);
}

#[tokio::test]
async fn upload_refuses_a_missing_path_an_empty_folder_and_a_bad_name() {
    let server = MockServer::start().await;
    let empty = TempDir::new().expect("a temp dir");
    let bad_name = TempDir::new().expect("a temp dir");
    write_pair(bad_name.path(), "app.js");

    let missing = Cli::new()
        .server(&server.uri())
        .args(upload(&empty.path().join("nope"), &[]))
        .run()
        .await;
    let none = Cli::new()
        .server(&server.uri())
        .args(upload(empty.path(), &[]))
        .run()
        .await;
    let name = Cli::new()
        .server(&server.uri())
        .args(upload(bad_name.path(), &["--url-prefix", "~/a/../b/"]))
        .run()
        .await;
    let release = Cli::new()
        .server(&server.uri())
        .args([
            "sourcemaps",
            "upload",
            &bad_name.path().display().to_string(),
            "--release",
            "",
            "--json",
        ])
        .run()
        .await;

    assert_eq!(missing.code, Some(40), "{missing:?}");
    assert_eq!(none.code, Some(40), "{none:?}");
    let error = &none.json()["errors"][0];
    assert_eq!(error["code"], "no_source_maps");
    // The plugin removes the maps, so its user must not look for them.
    let fix = error["fix"].as_str().unwrap_or_default();
    assert!(
        fix.starts_with("For Vite, use the plugin @mothtrap/vite") && fix.contains("this command is not necessary"),
        "{fix}"
    );
    assert_eq!(name.code, Some(20), "{name:?}");
    assert_eq!(release.code, Some(20), "{release:?}");
    assert_eq!(request_count(&server).await, 0);
}

#[tokio::test]
async fn upload_with_no_project_exits_22() {
    let server = MockServer::start().await;
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "app.js");

    let run = Cli::new()
        .server(&server.uri())
        .args([
            "sourcemaps",
            "upload",
            &dir.path().display().to_string(),
            "--release",
            "shop@2.4.1",
            "--json",
        ])
        .run()
        .await;

    assert_eq!(run.code, Some(22), "{run:?}");
}

#[tokio::test]
async fn the_upload_request_has_a_content_length() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(UPLOAD_PATH))
        .and(header_regex("content-length", "^[0-9]+$"))
        .respond_with(Stores)
        .mount(&server)
        .await;
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "app.js");

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &[]))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
}

// ---- sourcemaps upload: the names that the server matches ----

/// A folder that `git` and the CLI read as the root of a project.
fn project() -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    write(dir.path(), "package.json", "{}");
    dir
}

/// Writes a JS file that names its map in a comment, as Turbopack does.
fn write_linked(dir: &Path, js: &str, map_name: &str) {
    let url = map_name.replace('[', "%5B").replace(']', "%5D");
    write(dir, js, &format!("console.log(1);\n//# sourceMappingURL={url}\n"));
    let folder = Path::new(js).parent().unwrap_or_else(|| Path::new(""));
    write(
        dir,
        &folder.join(map_name).display().to_string(),
        r#"{"version":3,"sources":["turbopack:///[project]/lib/a.js"],"names":[],"mappings":"AAAA"}"#,
    );
}

/// The manifest that `next build` writes in its output folder.
fn write_next(dir: &Path, asset_prefix: &str) {
    write(dir, ".next/BUILD_ID", "abc");
    write(
        dir,
        ".next/required-server-files.json",
        &json!({"version": 1, "config": {"distDir": ".next", "basePath": "", "assetPrefix": asset_prefix}}).to_string(),
    );
}

/// Runs a dry run in `cwd` and gives its `data` and stderr.
async fn dry_run(cwd: &Path, args: &[&str]) -> (Value, String) {
    let run = Cli::new()
        .cwd(cwd)
        .env("MOTHTRAP_RELEASE", "shop@2.4.1")
        .args(["sourcemaps", "upload", "--dry-run", "--json"])
        .args(args.iter().copied())
        .run()
        .await;
    assert_eq!(run.code, Some(0), "{run:?}");
    (run.json()["data"].clone(), run.stderr)
}

/// The absolute path of `dir` with no slash at the start, as a frame of Node
/// gives it after `~/`.
fn absolute(dir: &Path) -> String {
    let path = fs::canonicalize(dir).expect("the real path").display().to_string();
    path.trim_start_matches('/').to_owned()
}

#[cfg(unix)]
#[tokio::test]
async fn upload_with_no_options_names_the_maps_of_a_next_build_after_the_urls_and_the_paths() {
    let dir = project();
    write_next(dir.path(), "");
    write_linked(dir.path(), ".next/static/chunks/3fhq.js", "3m8t.js.map");
    write_linked(
        dir.path(),
        ".next/static/chunks/app/orders/[id]/page-1a.js",
        "page-1a.js.map",
    );
    write_linked(
        dir.path(),
        ".next/server/chunks/[root-of-the-server]__1u7b.js",
        "[root-of-the-server]__9z.js.map",
    );
    // The cache and the dev server are not part of the build.
    write_pair(dir.path(), ".next/cache/old.js");
    write_pair(dir.path(), ".next/dev/static/chunks/dev.js");
    // Next.js writes a map for its polyfill file, but no script has it.
    write(dir.path(), ".next/static/chunks/polyfill.js.map", &map("polyfill.js"));

    let (data, stderr) = dry_run(dir.path(), &[]).await;

    let root = absolute(dir.path());
    assert_eq!(
        strings(&data["files"], "source_file"),
        [
            "~/_next/static/chunks/3fhq.js".to_owned(),
            "~/_next/static/chunks/app/orders/%5Bid%5D/page-1a.js".to_owned(),
            format!("~/{root}/.next/server/chunks/[root-of-the-server]__1u7b.js"),
        ]
    );
    assert_eq!(data["skipped"], json!({"maps": 1, "no_js_file": 1}));
    assert_eq!(data["release"]["version"], "shop@2.4.1");
    assert_eq!(data["release_source"], "MOTHTRAP_RELEASE");
    assert!(!stderr.contains("found no JS file"), "{stderr}");
    assert!(stderr.contains("--url-prefix"), "{stderr}");
}

#[tokio::test]
async fn a_folder_inside_a_next_build_gets_the_same_names() {
    let dir = project();
    write_next(dir.path(), "https://cdn.example.com/shop");
    write_linked(dir.path(), ".next/static/chunks/3fhq.js", "3m8t.js.map");

    for folder in [".next", ".next/static", ".next/static/chunks"] {
        let (data, _) = dry_run(dir.path(), &[folder]).await;
        assert_eq!(
            strings(&data["files"], "source_file"),
            ["~/shop/_next/static/chunks/3fhq.js"],
            "{folder}"
        );
    }
}

#[tokio::test]
async fn the_url_prefix_flag_replaces_the_names_of_a_next_build() {
    let dir = project();
    write_next(dir.path(), "");
    write_linked(dir.path(), ".next/server/chunks/a.js", "b.js.map");

    let (data, _) = dry_run(dir.path(), &[".next/server", "--url-prefix", "~/app/.next/server"]).await;

    assert_eq!(
        strings(&data["files"], "source_file"),
        ["~/app/.next/server/chunks/a.js"]
    );
}

#[tokio::test]
async fn a_map_of_two_js_files_is_sent_for_each_file_and_deleted_after_both() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    write_linked(dir.path(), "one/a.js", "../shared.js.map");
    write_linked(dir.path(), "two/b.js", "../shared.js.map");

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &["--delete-after"]))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(strings(&data["files"], "source_file"), ["~/one/a.js", "~/two/b.js"]);
    assert_eq!(data["files"][0]["deleted"], true);
    assert_eq!(data["files"][1]["deleted"], true);
    assert!(!dir.path().join("shared.js.map").exists());
}

#[tokio::test]
async fn the_script_tags_of_index_html_give_the_url_of_a_build() {
    let dir = project();
    write_pair(dir.path(), "dist/assets/index-1a.js");
    write(
        dir.path(),
        "dist/index.html",
        r#"<html><script type="module" crossorigin src="/shop/assets/index-1a.js"></script></html>"#,
    );

    for args in [&[][..], &["dist"], &["dist/assets"]] {
        let (data, _) = dry_run(dir.path(), args).await;
        assert_eq!(
            strings(&data["files"], "source_file"),
            ["~/shop/assets/index-1a.js"],
            "{args:?}"
        );
    }
}

#[tokio::test]
async fn a_folder_under_public_gets_its_url_path() {
    let dir = project();
    write_pair(dir.path(), "public/build/assets/app-3f.js");

    for args in [&[][..], &["public/build/assets"]] {
        let (data, _) = dry_run(dir.path(), args).await;
        assert_eq!(
            strings(&data["files"], "source_file"),
            ["~/build/assets/app-3f.js"],
            "{args:?}"
        );
    }
}

#[tokio::test]
async fn a_plain_dist_folder_keeps_the_root_url() {
    let dir = project();
    write_pair(dir.path(), "dist/main.js");
    write_pair(dir.path(), "dist/chunks/lazy.js");

    let (data, _) = dry_run(dir.path(), &[]).await;

    assert_eq!(
        strings(&data["files"], "source_file"),
        ["~/main.js", "~/chunks/lazy.js"]
    );
}

#[tokio::test]
async fn upload_skips_the_maps_that_no_error_can_use_and_counts_them() {
    let server = MockServer::start().await;
    mount_store(&server).await;
    let dir = TempDir::new().expect("a temp dir");
    write_pair(dir.path(), "app.js");
    write_pair(dir.path(), "node_modules/lib/index.js");
    write(dir.path(), "app.css.map", &map("app.css"));
    write(dir.path(), "index.d.ts.map", &map("index.d.ts"));
    write(
        dir.path(),
        "empty.js.map",
        r#"{"version":3,"sources":[],"sections":[]}"#,
    );
    write(
        dir.path(),
        "webpack-1a.js.map",
        r#"{"version":3,"sources":["webpack://_N_E/webpack/bootstrap","webpack://_N_E/webpack/runtime/chunk loaded"],"names":[],"mappings":"AAAA,ACAA"}"#,
    );

    let run = Cli::new()
        .server(&server.uri())
        .args(upload(dir.path(), &["--delete-after"]))
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let data = &run.json()["data"];
    assert_eq!(strings(&data["files"], "name"), ["~/app.js.map"]);
    assert_eq!(
        data["skipped"],
        json!({"maps": 5, "node_modules": 1, "not_a_script": 2, "empty": 1, "bundler_runtime": 1})
    );
    assert!(run.stderr.contains("skipped 5 maps"), "{}", run.stderr);
    // The web server must not serve a map that stays in the build.
    for name in ["app.css.map", "index.d.ts.map", "empty.js.map", "webpack-1a.js.map"] {
        assert!(!dir.path().join(name).exists(), "{name}");
    }
    assert!(dir.path().join("node_modules/lib/index.js.map").exists());
}

#[tokio::test]
async fn a_relative_script_tag_does_not_hide_the_path_under_public() {
    let dir = project();
    write_pair(dir.path(), "public/spa/assets/index-3f.js");
    write(
        dir.path(),
        "public/spa/index.html",
        r#"<script type="module" src="./assets/index-3f.js"></script>"#,
    );

    let (data, _) = dry_run(dir.path(), &["public/spa"]).await;

    assert_eq!(strings(&data["files"], "name"), ["~/spa/assets/index-3f.js.map"]);
}

#[tokio::test]
async fn the_client_folder_of_sveltekit_and_astro_is_the_root_of_the_site() {
    for (build, script, server) in [
        ("build", "client/_app/immutable/entry/app.3f.js", "server/chunks/api.js"),
        ("dist", "client/_astro/page.3f.js", "server/chunks/api.mjs"),
    ] {
        let dir = project();
        write_pair(dir.path(), &format!("{build}/{script}"));
        write_pair(dir.path(), &format!("{build}/{server}"));
        let browser = format!("~/{}.map", script.trim_start_matches("client/"));

        let (data, stderr) = dry_run(dir.path(), &[]).await;
        let names = strings(&data["files"], "name");
        assert!(names.contains(&browser), "{names:?}");
        if cfg!(unix) {
            let folder = fs::canonicalize(dir.path()).expect("a folder");
            let node = format!("~{}/{build}/{server}.map", folder.display());
            assert!(names.contains(&node), "{names:?}");
            assert!(stderr.contains(&format!("'~/app/{build}/server/'")), "{stderr}");
        }

        let folder = Path::new(build).join(script);
        let folder = folder.parent().expect("a folder").display().to_string();
        let (data, _) = dry_run(dir.path(), &[&folder]).await;
        assert_eq!(strings(&data["files"], "name"), [browser]);
    }
}

#[tokio::test]
async fn a_folder_with_only_maps_that_no_error_can_use_exits_40_and_tells_how_many() {
    let dir = TempDir::new().expect("a temp dir");
    write(dir.path(), "app.css.map", &map("app.css"));

    let run = Cli::new().args(upload(dir.path(), &["--dry-run"])).run().await;

    assert_eq!(run.code, Some(40), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "no_source_maps");
    assert!(
        error["message"].as_str().is_some_and(|text| text.contains("1 map")),
        "{error}"
    );
}

#[tokio::test]
async fn a_next_build_with_no_browser_map_names_the_option_of_next() {
    let empty = project();
    write_next(empty.path(), "");
    write(empty.path(), ".next/static/chunks/a.js", "1");
    let server_only = project();
    write_next(server_only.path(), "");
    write(server_only.path(), ".next/static/chunks/a.js", "1");
    write_linked(server_only.path(), ".next/server/chunks/a.js", "b.js.map");

    let none = Cli::new()
        .cwd(empty.path())
        .args(["sourcemaps", "upload", "--release", "1", "--dry-run", "--json"])
        .run()
        .await;
    assert_eq!(none.code, Some(40), "{none:?}");
    let error = &none.json()["errors"][0];
    assert_eq!(error["code"], "no_source_maps");
    assert!(
        error["fix"]
            .as_str()
            .is_some_and(|text| text.contains("productionBrowserSourceMaps")),
        "{error}"
    );

    if cfg!(unix) {
        let (_, stderr) = dry_run(server_only.path(), &[]).await;
        assert!(stderr.contains("productionBrowserSourceMaps"), "{stderr}");
    }
}

#[tokio::test]
async fn upload_with_no_build_folder_exits_40_and_names_the_folders() {
    let dir = project();

    let run = Cli::new()
        .cwd(dir.path())
        .args(["sourcemaps", "upload", "--release", "1", "--dry-run", "--json"])
        .run()
        .await;

    assert_eq!(run.code, Some(40), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "no_build_folder");
    for folder in [".next", "dist", "public/build"] {
        assert!(
            error["message"].as_str().is_some_and(|text| text.contains(folder)),
            "{error}"
        );
    }
}

#[tokio::test]
async fn the_release_comes_from_the_flag_the_sdk_variable_or_the_ci_commit() {
    let sha = "0123456789abcdef0123456789abcdef01234567";
    let dir = project();
    write_pair(dir.path(), "dist/app.js");
    let run = |args: &[&str], env: &[(&str, &str)]| {
        let mut cli = Cli::new()
            .cwd(dir.path())
            .args(["sourcemaps", "upload", "--dry-run", "--json"])
            .args(args.iter().copied());
        for (key, value) in env {
            cli = cli.env(key, value);
        }
        cli.run()
    };

    let flag = run(&["--release", "a"], &[("MOTHTRAP_RELEASE", "b")]).await.json();
    let vite = run(&[], &[("VITE_MOTHTRAP_RELEASE", "c"), ("GITHUB_SHA", sha)])
        .await
        .json();
    let ci = run(&[], &[("GITHUB_SHA", sha)]).await.json();
    let none = run(&[], &[]).await;

    assert_eq!(flag["data"]["release"]["version"], "a");
    assert_eq!(flag["data"]["release_source"], "flag");
    assert_eq!(vite["data"]["release"]["version"], "c");
    assert_eq!(ci["data"]["release"]["version"], sha);
    assert_eq!(ci["data"]["release_source"], "GITHUB_SHA");
    assert_eq!(none.code, Some(2), "{none:?}");
    assert_eq!(none.json()["errors"][0]["code"], "no_release");
}

// ---- sourcemaps list ----

fn page(items: &[Value], next_cursor: Option<&str>) -> Value {
    json!({
        "data": items,
        "meta": {"per_page": 100, "total": null, "next_cursor": next_cursor, "prev_cursor": null, "from": null, "to": null},
    })
}

async fn mount_releases(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/3/releases"))
        .and(query_param("cursor", "r2"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(page(&[json!({"id": 7, "version": "shop@2.4.0"})], None)),
        )
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/3/releases"))
        .and(query_param_is_missing("cursor"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(page(&[json!({"id": 8, "version": "shop@2.4.1"})], Some("r2"))),
        )
        .mount(server)
        .await;
}

#[tokio::test]
async fn list_finds_the_release_by_version_and_lists_its_maps() {
    let server = MockServer::start().await;
    mount_releases(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v1/projects/3/releases/7/source-maps"))
        .and(bearer_token(TOKEN))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(
            &[json!({"id": 100, "name": "~/app.js.map", "source_file": "~/app.js", "size": 80})],
            None,
        )))
        .mount(&server)
        .await;

    let run = Cli::new()
        .server(&server.uri())
        .args([
            "sourcemaps",
            "list",
            "--release",
            "shop@2.4.0",
            "--project",
            "3",
            "--json",
        ])
        .run()
        .await;

    assert_eq!(run.code, Some(0), "{run:?}");
    let envelope = run.json();
    assert_eq!(envelope["command"], "client.sourcemaps.list");
    let data = &envelope["data"];
    assert_eq!(data["release"], json!({"id": 7, "version": "shop@2.4.0"}));
    assert_eq!(data["items"][0]["name"], "~/app.js.map");
    assert_eq!(data["next_cursor"], Value::Null);
    let requests = server.received_requests().await.expect("the requests");
    assert!(
        requests
            .iter()
            .filter(|request| request.url.path() == "/api/v1/projects/3/releases")
            .all(|request| request.url.query().is_some_and(|query| query.contains("per_page=100"))),
        "the lookup reads the largest pages"
    );
}

#[tokio::test]
async fn list_of_an_unknown_release_exits_21() {
    let server = MockServer::start().await;
    mount_releases(&server).await;

    let run = Cli::new()
        .server(&server.uri())
        .args([
            "sourcemaps",
            "list",
            "--release",
            "shop@9.9.9",
            "--project",
            "3",
            "--json",
        ])
        .run()
        .await;

    assert_eq!(run.code, Some(21), "{run:?}");
    let error = &run.json()["errors"][0];
    assert_eq!(error["code"], "release_not_found");
    assert_eq!(error["next"], "mothtrap releases list --project 3");
}
