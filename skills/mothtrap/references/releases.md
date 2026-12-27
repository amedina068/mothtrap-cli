# Commands: `mothtrap releases`, `mothtrap sourcemaps`, `mothtrap deploys`

The facts of mothtrap-cli 0.3.0. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap releases list

List the releases of the project, newest first, with their counts of events and new issues.

- Usage: `mothtrap releases list [OPTIONS]`
- API route: GET /api/v1/projects/{project}/releases. A server older than v0.8.0 gets the project id: the CLI finds a slug in GET /api/v1/projects.
- Token ability: `releases:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `20`, `21`, `22`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{items[{id, version, created_at, first_event, last_event, events, new_issues, last_deploy{environment, deployed_at}}], next_cursor}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--all` | none | off | Get all the pages. Then next_cursor is null. |
| `--limit N` | text | none | The number of records in each page of the server, from 1 to 100. The server default is 25. |
| `--cursor CURSOR` | text | none | Start at this cursor: the next_cursor of an earlier page. |

Examples:

```sh
mothtrap releases list
mothtrap releases list --project shop --limit 5 --fields version,events,new_issues
mothtrap releases list --all
```

## mothtrap sourcemaps upload

Check the source maps on this computer, then upload them to a release in groups of 20 files and 48 MiB.

- Usage: `mothtrap sourcemaps upload [OPTIONS] [DIR|FILE]...`
- API route: POST /api/v1/projects/{project}/source-maps (multipart: release, url_prefix, files[]). One request for each group of at most 20 maps and 48 MiB.
- Token ability: `releases:write`
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `13`, `20`, `21`, `22`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{release{id, version}, release_source, dry_run, files[{path, js_file, name, source_file, size, group, status, deleted, map}], groups[{group, url_prefix, files, bytes, status, error}], skipped{maps, node_modules, not_a_script, empty, bundler_runtime, no_js_file, windows_path}}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `DIR\|FILE` | a list | no | A folder of the build, a .map file, or a JS file. A folder gives each .map file under it. The default is the first folder with a map: .next, dist, build, out, public/build or .output/public. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--release VERSION` | text | none | The release of the build. It must be the release that the SDK sends. The default is MOTHTRAP_RELEASE, VITE_MOTHTRAP_RELEASE, NEXT_PUBLIC_MOTHTRAP_RELEASE, the commit of the CI env, or git rev-parse HEAD. |
| `--url-prefix PREFIX` | text | none | The start of each map name: ~/ and the URL path of the folder, or a full URL for one host only. The default comes from the build: the Next.js config, the script tags of index.html, or the public folder. Else it is ~/. |
| `--dry-run` | none | off | Check the maps and print the groups, the files and the sizes. Send nothing and delete nothing. |
| `--delete-after` | none | off | Delete each .map file of the build after the server stores its group (HTTP 201). The JS files stay. |

Examples:

```sh
mothtrap sourcemaps upload
mothtrap sourcemaps upload --dry-run
mothtrap sourcemaps upload public/build/assets --release "$(git rev-parse HEAD)" --url-prefix '~/build/assets/'
mothtrap sourcemaps upload dist --release shop@2.4.1 --dry-run
mothtrap sourcemaps upload dist/app.js dist/vendor.js --release shop@2.4.1 --project 3 --delete-after
```

## mothtrap sourcemaps list

List the stored source maps of a release.

- Usage: `mothtrap sourcemaps list [OPTIONS] --release <VERSION>`
- API route: GET /api/v1/projects/{project}/releases/{release}/source-maps. The CLI first reads GET /api/v1/projects/{project}/releases to find the id of the version.
- Token ability: `releases:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `20`, `21`, `22`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{release{id, version}, items[{id, name, source_file, debug_id, sha256, size, last_used_at, created_at, updated_at}], next_cursor}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--release VERSION` | text | none | The release version, exactly as the upload sent it. |
| `--all` | none | off | Get all the pages. Then next_cursor is null. |
| `--limit N` | text | none | The number of records in each page of the server, from 1 to 100. The server default is 25. |
| `--cursor CURSOR` | text | none | Start at this cursor: the next_cursor of an earlier page. |

Examples:

```sh
mothtrap sourcemaps list --release shop@2.4.1
mothtrap sourcemaps list --release "$(git rev-parse HEAD)" --project 3 --all --fields name,size,debug_id
```

## mothtrap deploys new

Record a deploy of a release to an environment. A retry with the same --id records no second deploy.

- Usage: `mothtrap deploys new [OPTIONS] --release <VERSION> --env <ENV>`
- API route: POST /api/v1/projects/{project}/releases/{version}/deploys (JSON: id, environment, commit{sha, repository}, name, url, started_at, finished_at). The CLI URL-encodes the version. The server creates the release if it does not exist.
- Token ability: `releases:write`
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `13`, `20`, `21`, `22`, `30`, `31`, `32`, `33`
- JSON `data`: `{deploy{id, client_id, release, environment, deployed_at, started_at, finished_at, commit{sha, repository, url}, name, url}, created, client_id, dry_run, sources{commit, repository}, request{method, path, body}}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--release VERSION` | text | none | The release of the deploy. It must be the release that the SDK sends, for example the commit SHA. The server creates the release if it does not exist. |
| `--env ENV` | text | none | The environment of the deploy, for example production. 1 to 64 characters. |
| `--commit SHA` | text | none | The commit SHA of the deploy: 7 to 40 hex characters. Default: the CI env (GITHUB_SHA, CI_COMMIT_SHA), then git rev-parse HEAD. |
| `--repository OWNER/NAME` | text | none | The repository as owner/name. Default: the CI env (GITHUB_REPOSITORY, CI_PROJECT_PATH), then the origin remote of git. |
| `--name NAME` | text | none | A name for the deploy, for example the CI job. 1 to 200 characters. |
| `--deploy-url URL` | text | none | A link to the deploy, for example the CI run: an http or https URL. The global --url flag is the instance URL. |
| `--started-at TIME` | text | none | The start time of the deploy in RFC 3339, for example 2026-12-19T10:00:00Z. |
| `--finished-at TIME` | text | none | The end time of the deploy in RFC 3339. The server uses it as the deploy time. |
| `--id UUID` | text | none | The id of the deploy: a UUID. Default: a new UUID v4. A second request with the same id records no second deploy. |
| `--dry-run` | none | off | Print the request (the method, the path and the body) and send nothing. It needs no URL and no token. |

Examples:

```sh
mothtrap deploys new --release "$GITHUB_SHA" --env production
mothtrap deploys new --release shop@2.4.1 --env staging --project 3 --dry-run
mothtrap deploys new --release shop@2.4.1 --env production --id 5d6e7f80-9a1b-4c2d-8e3f-4a5b6c7d8e9f --name "forge #123"
```
<!-- mothtrap-cli-version: 0.3.0 sha256: 9fafc0d345c37a88c05cb408e34260989d3c1a99c4c3782ab7d867a9b810a84e -->
