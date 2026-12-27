# Commands: `mothtrap sourcemaps`

The facts of mothtrap-cli 0.2.1. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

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
<!-- mothtrap-cli-version: 0.2.1 sha256: 4921ee4e86027437d4b5cf9ca9545b8ed25113a546d5a977197dc97133157ae8 -->
