---
name: mothtrap-release
description: Sends release data to Mothtrap from CI. Uploads the JavaScript source maps of a release and records each deploy with its commit. Use for a release or deploy step in GitHub Actions, GitLab CI or another CI, for the source maps of Next.js, Vite or webpack, for a minified stack trace with no original lines, or for the mothtrap sourcemaps and mothtrap deploys commands.
metadata:
  author: mothtrap
  mothtrap-cli-version: 0.3.0
---

# Mothtrap releases from CI

Use this workflow in a CI job. It sends the source maps of a release, then records the deploy.

- With the source maps, Mothtrap shows the original file and line of each frame of a minified stack trace.
- With the deploy, Mothtrap knows when each release went live in each environment, and which commit it holds.

The `mothtrap` skill has the login, the settings, the envelope and the exit codes.

## Rules

- CI needs a token with the `releases:write` ability. Keep it in the CI secret `MOTHTRAP_TOKEN`. Never write the token in a file.
- Set `MOTHTRAP_URL`, `MOTHTRAP_TOKEN` and `MOTHTRAP_PROJECT` in the env of the job. Do not run `auth login` in CI.
- Use the commit SHA as the release name. The SDK of the app must send the same release name.
- Upload the source maps before you deploy the files. Then `--delete-after` removes the maps, and the web server does not serve them.
- `deploys new` needs Mothtrap server v0.7.0 or later. An older server exits 33. Then tell the user the minimum server version.

## The workflow

1. Name the release. In GitHub Actions, `$GITHUB_SHA` is the commit SHA. In another CI, use `$(git rev-parse HEAD)`. The upload and the deploy create the release in Mothtrap if it does not exist.

2. Give the same release name to the `release` option of the SDK in the app. For a Vite app, set `VITE_MOTHTRAP_RELEASE` at build time, and pass `import.meta.env.VITE_MOTHTRAP_RELEASE` to the SDK. For a Next.js app, use `NEXT_PUBLIC_MOTHTRAP_RELEASE`. If a variable is set, the upload uses it when the command has no `--release`. Use one form of the SHA everywhere, the full SHA or the short SHA.

3. Build with source maps. A hidden map has no `sourceMappingURL` comment in the JS file.

   - Next.js: set `productionBrowserSourceMaps: true` in `next.config.js`. The default build writes the server maps. With `next build --webpack`, also set `experimental.serverSourceMaps: true`.
   - Vite: use the plugin `@mothtrap/vite`, which sends the maps in the build and removes them, and skip steps 4 and 5. For a server older than v0.12.0, set `build.sourcemap` to `'hidden'` in `vite.config.ts`.
   - webpack: set `devtool` to `'hidden-source-map'` in `webpack.config.js`.

   [references/bundlers.md](references/bundlers.md) has the config files, the other bundlers and the `--url-prefix` rules.

4. Do a dry run. It sends nothing, deletes nothing and needs no token. With no folder, the CLI uses the first folder with a map: `.next`, `dist`, `build`, `out`, `public/build` or `.output/public`.

   ```sh
   mothtrap sourcemaps upload --release "$GITHUB_SHA" --dry-run
   ```

   If the dry run exits 20, read `errors`. Each bad map has one item. Fix the build, then run the dry run again.

5. Upload the maps. `--delete-after` deletes each `.map` file after the server stores its group. The JS files stay.

   ```sh
   mothtrap sourcemaps upload --release "$GITHUB_SHA" --delete-after
   ```

   The CLI sends the maps in groups of 20 files and 48 MiB. It finds the name of each map in the build, so `--url-prefix` is usually not necessary. It skips the maps that no error can use, and says how many. If a Next.js app runs in a folder that is not the build folder, for example in a container, read [references/bundlers.md](references/bundlers.md) first.

6. Deploy the app with your own deploy step.

7. Record the deploy after the new release is live.

   ```sh
   mothtrap deploys new --release "$GITHUB_SHA" --env production
   ```

   The CLI finds the commit and the repository in this order:

   1. The flags `--commit` and `--repository`. A flag always wins.
   2. The CI env: `GITHUB_SHA` and `GITHUB_REPOSITORY`, `CI_COMMIT_SHA` and `CI_PROJECT_PATH`, `BITBUCKET_COMMIT` and `BITBUCKET_REPO_FULL_NAME`, `CIRCLE_SHA1` and `CIRCLE_PROJECT_USERNAME` with `CIRCLE_PROJECT_REPONAME`.
   3. git: `git rev-parse HEAD`, and `owner/name` from the URL of the `origin` remote.

   `data.sources` tells where each value came from. With no git and no CI env, the deploy has no commit. A repository that is not `owner/name`, for example a GitLab subgroup, gives a warning, and the CLI sends no repository.

8. If `deploys new` exits 30, 31 or 32, retry with the same id. Read the id in `data.client_id` of the envelope. The same id records no second deploy.

   ```sh
   mothtrap deploys new --release "$GITHUB_SHA" --env production --id 5d6e7f80-9a1b-4c2d-8e3f-4a5b6c7d8e9f
   ```

   A replay with the same id gives `created: false` and exit 0. If the retry exits 31 again, check `MOTHTRAP_URL` and the proxy. The CLI writes the id in the job log too.

   A re-run of a failed GitHub job runs all its steps again, with the build and the app deploy. To retry only the deploy record, run the command above with the id from the log. To retry in the same step, make the id before the first try:

   ```sh
   DEPLOY_ID=$(uuidgen)
   mothtrap deploys new --release "$GITHUB_SHA" --env production --id "$DEPLOY_ID" \
     || mothtrap deploys new --release "$GITHUB_SHA" --env production --id "$DEPLOY_ID"
   ```

9. Check the release:

   ```sh
   mothtrap releases list --limit 5 --fields version,events,new_issues,last_deploy
   mothtrap sourcemaps list --release "$GITHUB_SHA" --fields name,size
   ```

To see the request of a deploy before you send it, add `--dry-run`. It sends nothing and needs no URL and no token.

## GitHub Actions job

This job builds a Vite app, uploads the maps, deploys the app and records the deploy. Replace the URL, the project and the deploy step.

```yaml
name: Release

on:
  push:
    branches: [main]

jobs:
  release:
    runs-on: ubuntu-latest
    env:
      MOTHTRAP_URL: https://errors.example.com
      MOTHTRAP_TOKEN: ${{ secrets.MOTHTRAP_TOKEN }}
      MOTHTRAP_PROJECT: shop
      VITE_MOTHTRAP_RELEASE: ${{ github.sha }}
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
      - uses: actions/setup-node@8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce # v7.2.0
        with:
          node-version: 22
      - name: Install the Mothtrap CLI
        run: |
          curl --proto '=https' --tlsv1.2 -LsSf https://github.com/amedina068/mothtrap-cli/releases/download/v0.3.0/mothtrap-cli-installer.sh | sh
          echo "$HOME/.cargo/bin" >> "$GITHUB_PATH"
      - name: Build
        run: |
          npm ci
          npm run build
      - name: Check the source maps
        run: |
          mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --dry-run
      - name: Upload the source maps
        run: |
          mothtrap sourcemaps upload dist --release "$GITHUB_SHA" --delete-after
      - name: Deploy the app
        run: ./scripts/deploy.sh
      - name: Record the deploy
        run: |
          DEPLOY_ID=$(uuidgen)
          mothtrap deploys new --release "$GITHUB_SHA" --env production --id "$DEPLOY_ID" \
            --deploy-url "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID" \
            || mothtrap deploys new --release "$GITHUB_SHA" --env production --id "$DEPLOY_ID" \
            --deploy-url "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID"
```

[references/ci.md](references/ci.md) has a GitLab CI job, the exit codes of each step and the fixes.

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
<!-- mothtrap-cli-version: 0.3.0 sha256: 8a96c3cf4867d1f0a39519fc58437a1564ae5bd7415c5f572d417a31f901641c -->
