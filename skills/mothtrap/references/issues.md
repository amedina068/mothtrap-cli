# Commands: `mothtrap issues`, `mothtrap events`

The facts of mothtrap-cli 0.1.0. The generator wrote this file from the command registry. `mothtrap commands <name> --json` gives the same facts as JSON.

## mothtrap issues list

List the issues of the project, with the filters of the dashboard.

- Usage: `mothtrap issues list [OPTIONS]`
- API route: GET /api/v1/projects/{project}/issues. A server older than v0.8.0 gets the project id: the CLI finds a slug in GET /api/v1/projects.
- Token ability: `issues:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `20`, `21`, `22`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{items[{id, short_id, project_id, title, culprit, level, platform, status, is_regression, regressed_at, resolved_at, resolved_in_release, resolved_in_next_release, muted_until, first_seen, first_release, last_release, assignee{id, name}, last_seen, times_seen, users_seen}], next_cursor}`

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--status STATUS` | one of `unresolved`, `resolved`, `muted`, `all` | none | Keep the issues with this status. The server default is unresolved. |
| `--level LEVEL` | one of `fatal`, `critical`, `error`, `warning`, `info`, `debug` | none | Keep the issues of this level. Repeat the flag to keep more levels. |
| `--env ENV` | text | none | Keep the issues with an event in this environment. |
| `--release VERSION` | text | none | Keep the issues with an event in this release version. |
| `--tag KEY:VALUE` | a list | none | Keep the issues with an event that has this tag. Repeat the flag to need more tags. The server takes at most 3. |
| `--query TEXT` | text | none | Keep the issues with this text in the title or the culprit. A short id, for example MOTH-123, also matches. |
| `--sort SORT` | one of `last_seen`, `first_seen`, `events`, `users` | none | The order of the issues, always descending. The server default is last_seen. |
| `--all` | none | off | Get all the pages. Then next_cursor is null. |
| `--limit N` | text | none | The number of issues in each page of the server, from 1 to 100. The server default is 25. |
| `--cursor CURSOR` | text | none | Start at this cursor: the next_cursor of an earlier page. |

Examples:

```sh
mothtrap issues list
mothtrap issues list --project shop --level error --sort events --limit 10
mothtrap issues list --status all --query MOTH-123 --fields id,short_id,title
mothtrap issues list --all --env production --release shop@2.4.0 --tag browser:Chrome
```

## mothtrap issues show

Show one or more issues by id or short id, with the latest event, the stack trace and the code locations.

- Usage: `mothtrap issues show [OPTIONS] <ID|SHORT-ID>...`
- API route: GET /api/v1/issues/{issue}. A server older than v0.8.0 gets the number of a short id. The CLI builds code_locations from the in-app frames.
- Token ability: `issues:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `{items[{issue{id, short_id, project_id, title, culprit, level, platform, status, is_regression, regressed_at, resolved_at, resolved_in_release, resolved_in_next_release, muted_until, first_seen, first_release, last_release, assignee{id, name}, last_seen, times_seen, users_seen}, code_locations[{filename, abs_path, lineno, colno, function, module, pre_context[], context_line, post_context[], source_url}], notice, untrusted_event_data{event, navigation, exceptions[{type, value, module, mechanism, frames[], raw_frames}], breadcrumbs[], tags[], user, request, contexts, laravel, tickets[], suspect_commits}}]}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ID\|SHORT-ID` | a list | yes | The id or the short id of each issue, for example 123 or MOTH-123. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--event UUID` | text | none | Show this event of the issue, not the latest event. Give one issue only. |

Examples:

```sh
mothtrap issues show MOTH-123
mothtrap issues show 41 42 MOTH-43 --fields id,title,code_locations
mothtrap issues show MOTH-123 --event 0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6f
```

## mothtrap issues resolve

Resolve one or more issues now, in a release, or in the next release.

- Usage: `mothtrap issues resolve [OPTIONS] <ID|SHORT-ID>...`
- API route: PATCH /api/v1/issues/{issue} with {status: resolved}, one request for each id. A server older than v0.8.0 gets the number of a short id.
- Token ability: `issues:write`
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `13`, `20`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `{items[{id, short_id, ok, status, resolved_in_release, resolved_in_next_release} | {id, ok, error}]}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ID\|SHORT-ID` | a list | yes | The id or the short id of each issue, for example 123 or MOTH-123. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--in-release VERSION` | text | none | Resolve in this release version. A new event of an older release then does not open the issue again. |
| `--next-release` | none | off | Resolve in the next release: the server uses the latest release of the issue. |

Examples:

```sh
mothtrap issues resolve MOTH-123
mothtrap issues resolve MOTH-123 MOTH-124 --in-release shop@2.4.1
mothtrap issues resolve 41 --next-release
```

## mothtrap issues unresolve

Set one or more resolved or muted issues back to unresolved.

- Usage: `mothtrap issues unresolve [OPTIONS] <ID|SHORT-ID>...`
- API route: PATCH /api/v1/issues/{issue} with {status: unresolved}, one request for each id. A server older than v0.8.0 gets the number of a short id.
- Token ability: `issues:write`
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `13`, `20`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `{items[{id, short_id, ok, status} | {id, ok, error}]}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ID\|SHORT-ID` | a list | yes | The id or the short id of each issue, for example 123 or MOTH-123. |

Examples:

```sh
mothtrap issues unresolve MOTH-123
mothtrap issues unresolve 41 42 MOTH-43
```

## mothtrap issues mute

Mute one or more issues until an unresolve, until a time, or for a duration.

- Usage: `mothtrap issues mute [OPTIONS] <ID|SHORT-ID>...`
- API route: PATCH /api/v1/issues/{issue} with {status: muted, muted_until}, one request for each id. --for becomes muted_until.
- Token ability: `issues:write`
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `13`, `20`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `{items[{id, short_id, ok, status, muted_until} | {id, ok, error}]}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ID\|SHORT-ID` | a list | yes | The id or the short id of each issue, for example 123 or MOTH-123. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--for DURATION` | text | none | Mute for this time from now: a number and m, h, d or w, for example 30m, 24h, 7d or 2w. |
| `--until TIME` | text | none | Mute until this time: an RFC 3339 time, for example 2026-12-31T09:00:00Z, or a date. The time must be after now. |

Examples:

```sh
mothtrap issues mute MOTH-123
mothtrap issues mute MOTH-123 MOTH-124 --for 24h
mothtrap issues mute 41 --until 2026-12-31T09:00:00Z
```

## mothtrap issues assign

Set or remove the assignee of one or more issues.

- Usage: `mothtrap issues assign [OPTIONS] --to <USER_ID|EMAIL|me|none> <ID|SHORT-ID>...`
- API route: PATCH /api/v1/issues/{issue} with {assignee_id} or {assignee_email}, one request for each id. --to me first reads GET /api/v1/me (server v0.7.0). An email needs server v0.8.0.
- Token ability: `issues:write`
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `13`, `20`, `21`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{items[{id, short_id, ok, assignee{id, name}} | {id, ok, error}]}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ID\|SHORT-ID` | a list | yes | The id or the short id of each issue, for example 123 or MOTH-123. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--to USER_ID\|EMAIL\|me\|none` | text | none | The new assignee: a user id, the email of a member (server v0.8.0 or later), me (the user of the token, server v0.7.0 or later), or none to remove the assignee. |

Examples:

```sh
mothtrap issues assign MOTH-123 --to 4
mothtrap issues assign MOTH-123 MOTH-124 --to me
mothtrap issues assign MOTH-123 --to ana@example.com
mothtrap issues assign 41 --to none
```

## mothtrap issues comment

Add a comment to an issue as the user of the token. Each call adds a new comment.

- Usage: `mothtrap issues comment [OPTIONS] --body <TEXT|-> <ID|SHORT-ID>`
- API route: POST /api/v1/issues/{issue}/comments with {body}. Not idempotent: each call adds a comment.
- Token ability: `issues:write`
- Changes data: yes
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `13`, `20`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `{comment{id, body, user{id, name}, created_at}}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ID\|SHORT-ID` | text | yes | The id or the short id of the issue, for example 123 or MOTH-123. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--body TEXT\|-` | text | none | The plain text of the comment, 1 to 10,000 characters. Give - to read the text from stdin. |

Examples:

```sh
mothtrap issues comment MOTH-123 --body "Fixed in abc123: the card can be null."
mothtrap issues comment 41 --body - < notes.txt
git log -1 --format=%B | mothtrap issues comment MOTH-123 --body -
```

## mothtrap issues comments

List the comments of an issue, oldest first.

- Usage: `mothtrap issues comments [OPTIONS] <ID|SHORT-ID>`
- API route: GET /api/v1/issues/{issue}/comments. The CLI follows meta.next_cursor when the server sends one.
- Token ability: `issues:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `{items[{id, body, user{id, name}, created_at}]}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ID\|SHORT-ID` | text | yes | The id or the short id of the issue, for example 123 or MOTH-123. |

Examples:

```sh
mothtrap issues comments MOTH-123
mothtrap issues comments 41 --fields id,body,created_at
```

## mothtrap events list

List the stored events of an issue, newest first.

- Usage: `mothtrap events list [OPTIONS] <ISSUE_ID>`
- API route: GET /api/v1/issues/{issue}/events. A server older than v0.8.0 gets the number of a short id.
- Token ability: `issues:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `20`, `21`, `30`, `31`, `32`, `40`
- JSON `data`: `{items[{event_id, issue_id, received_at, occurred_at, environment, release, level, platform, user_id, payload_size}], next_cursor}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `ISSUE_ID` | text | yes | The id or the short id of the issue, for example 123 or MOTH-123. |

Flags:

| Flag | Value | Default | Help |
|---|---|---|---|
| `--all` | none | off | Get all the pages. Then next_cursor is null. |
| `--limit N` | text | none | The number of records in each page of the server, from 1 to 100. The server default is 25. |
| `--cursor CURSOR` | text | none | Start at this cursor: the next_cursor of an earlier page. |

Examples:

```sh
mothtrap events list MOTH-123
mothtrap events list 123 --limit 5 --fields event_id,received_at,release
mothtrap events list MOTH-123 --all
```

## mothtrap events show

Show one event of the project by its id, with its issue, the stack trace and the code locations.

- Usage: `mothtrap events show [OPTIONS] <EVENT_ID>`
- API route: GET /api/v1/projects/{project}/events/{event}. The CLI builds code_locations from the in-app frames.
- Token ability: `issues:read`
- Changes data: no
- Can stop so that a person acts (exit 15): no
- Exit codes: `0`, `1`, `2`, `10`, `11`, `12`, `21`, `22`, `30`, `31`, `32`, `33`, `40`
- JSON `data`: `{issue{id, short_id, project_id, title, culprit, level, platform, status, is_regression, regressed_at, resolved_at, resolved_in_release, resolved_in_next_release, muted_until, first_seen, first_release, last_release, assignee{id, name}, last_seen, times_seen, users_seen}, code_locations[{filename, abs_path, lineno, colno, function, module, pre_context[], context_line, post_context[], source_url}], notice, untrusted_event_data{event, navigation, exceptions[{type, value, module, mechanism, frames[], raw_frames}], breadcrumbs[], tags[], user, request, contexts, laravel, tickets[], suspect_commits}}`

Arguments:

| Argument | Type | Required | Help |
|---|---|---|---|
| `EVENT_ID` | text | yes | The event id that the SDK sent: a UUID, with or without hyphens. |

Examples:

```sh
mothtrap events show 0f3c2a4e-8d1b-4c3a-9e5f-1a2b3c4d5e6f
mothtrap events show 0f3c2a4e8d1b4c3a9e5f1a2b3c4d5e6f --project shop --fields id,title,code_locations
```
<!-- mothtrap-cli-version: 0.1.0 sha256: fc06d7a689bf0610d89afa20e7c8b62de925a7022eb51dcb83fe7a4b5edc862f -->
