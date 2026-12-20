---
name: mothtrap-release
description: Upload source maps and record deploys to Mothtrap from CI. Use for GitHub Actions or GitLab CI release steps, Vite hidden source maps, or a missing stack trace after minification.
metadata:
  author: mothtrap
  mothtrap-cli-version: 0.1.0
---

# Mothtrap releases from CI

Use these steps to send the source maps of a release from CI, then record the deploy. With the source maps, Mothtrap shows the original file and line of each frame of a minified stack trace. With the deploy, Mothtrap knows when each release went live and which commit it holds. The `mothtrap` skill has the login, the settings, the envelope and the exit codes.

## Rules

- CI needs a token with the `releases:write` ability. Keep it in the CI secret `MOTHTRAP_TOKEN`.
- Use the commit SHA as the release name. The SDK of the app must send the same release name.
- Upload the source maps before the new release gets traffic.
- Do not serve the source maps from the web server. Build hidden source maps, then remove them after the upload.

## Upload source maps

1. Build with hidden source maps. In Vite, set `build.sourcemap` to `"hidden"`.

2. Check the maps on this computer. A dry run sends nothing.

   ```sh
   mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --dry-run
   ```

3. Upload the maps. `--delete-after` removes each local map after the server accepts its group.

   ```sh
   mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --delete-after
   ```

The CLI sends the maps in groups of 20 files and 48 MiB. The default `--url-prefix` is `~/`, the root of each host.

## GitHub Actions

```yaml
- name: Upload the source maps to Mothtrap
  env:
    MOTHTRAP_URL: https://errors.example.com
    MOTHTRAP_TOKEN: ${{ secrets.MOTHTRAP_TOKEN }}
    MOTHTRAP_PROJECT: shop
  run: mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --delete-after

# The deploy step of the app comes here.

- name: Record the deploy in Mothtrap
  env:
    MOTHTRAP_URL: https://errors.example.com
    MOTHTRAP_TOKEN: ${{ secrets.MOTHTRAP_TOKEN }}
    MOTHTRAP_PROJECT: shop
  run: mothtrap deploys new --release "$GITHUB_SHA" --env production
```

## Check the release

```sh
mothtrap releases list --limit 5
mothtrap sourcemaps list --release "$GITHUB_SHA"
```

## Record the deploy

Record the deploy after the new release is live. The deploy needs Mothtrap server v0.7.0 or later. An older server exits 33.

1. Look at the request first. A dry run sends nothing and needs no token.

   ```sh
   mothtrap deploys new --release "$GITHUB_SHA" --env production --dry-run
   ```

2. Record the deploy.

   ```sh
   mothtrap deploys new --release "$GITHUB_SHA" --env production
   ```

3. If the command fails with exit 30, 31 or 32, read `data.client_id` of the envelope. Run the command again with this id. The same id records no second deploy.

   ```sh
   mothtrap deploys new --release "$GITHUB_SHA" --env production --id "$DEPLOY_ID"
   ```

   You can also make the id before the first try, for example with `DEPLOY_ID=$(uuidgen)`.

The CLI finds the commit and the repository in this order:

1. The flags `--commit` and `--repository`. A flag always wins.
2. The CI env: `GITHUB_SHA` and `GITHUB_REPOSITORY`, `CI_COMMIT_SHA` and `CI_PROJECT_PATH`, `BITBUCKET_COMMIT` and `BITBUCKET_REPO_FULL_NAME`, `CIRCLE_SHA1`.
3. git: `git rev-parse HEAD`, and `owner/name` from the URL of the `origin` remote.

With no git and no CI env, the deploy has no commit. A repository that is not `owner/name`, for example a GitLab subgroup, gives a warning, and the CLI sends no repository.

The server creates the release if it does not exist. A replay with the same id gives `created: false` and exit 0. An unknown project exits 21.

## Commands

| Command | Summary |
|---|---|
| `mothtrap releases list` | List the releases of the project, newest first, with their counts of events and new issues. |

The usage, the flags, the examples, the exit codes and the JSON `data` of each command are in [references/releases.md](references/releases.md).

| Command | Summary |
|---|---|
| `mothtrap sourcemaps upload` | Check the source maps on this computer, then upload them to a release in groups of 20 files and 48 MiB. |
| `mothtrap sourcemaps list` | List the stored source maps of a release. |

The usage, the flags, the examples, the exit codes and the JSON `data` of each command are in [references/sourcemaps.md](references/sourcemaps.md).

| Command | Summary |
|---|---|
| `mothtrap deploys new` | Record a deploy of a release to an environment. A retry with the same --id records no second deploy. |

The usage, the flags, the examples, the exit codes and the JSON `data` of each command are in [references/deploys.md](references/deploys.md).
<!-- mothtrap-cli-version: 0.1.0 sha256: 492ed844361014899499818889ef1966cb92d8b6d553ab5a409ae60c2aa2fb16 -->
