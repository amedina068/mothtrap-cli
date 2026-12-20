# Commands: `mothtrap deploys`

The facts of mothtrap-cli 0.1.0-beta.1. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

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
<!-- mothtrap-cli-version: 0.1.0-beta.1 sha256: 777a212c0139f6f536216695f1fd84d265e50a3253598265bba065acfdf6c931 -->
