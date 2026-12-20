---
name: mothtrap-release
description: Upload source maps and record deploys to Mothtrap from CI. Use for GitHub Actions or GitLab CI release steps, Vite hidden source maps, or a missing stack trace after minification.
metadata:
  author: mothtrap
  mothtrap-cli-version: {{version}}
---

# Mothtrap releases from CI

Use these steps to send the source maps of a release from CI. Then Mothtrap shows the original file and line of each frame of a minified stack trace. The `mothtrap` skill has the login, the settings, the envelope and the exit codes.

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
```

## Check the release

```sh
mothtrap releases list --limit 5
mothtrap sourcemaps list --release "$GITHUB_SHA"
```

## Deploys

This CLI version cannot record a deploy. The `deploys new` command comes in a later version.

## Commands

<!-- generated:commands releases -->

<!-- generated:commands sourcemaps -->
