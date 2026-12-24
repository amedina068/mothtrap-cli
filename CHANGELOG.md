# Changelog

This file lists the changes that a user of `mothtrap` can see. The newest version is first.

## Unreleased

### Source maps

- `mothtrap sourcemaps upload` works with no argument. It finds the build folder, the release and the map names. `--release`, `--url-prefix` and the path are now optional.
- The upload of a Next.js build now gives names that match the frames of an error. Before this version, the maps had names that no frame has. Then the upload worked, but the stack traces stayed minified.
  - A browser map gets the `/_next/` path, with `basePath` and `assetPrefix` from the config of the build.
  - A server map gets the full path of the build folder, because Node.js sends the full path of each file.
  - A map with a name different from its JS file goes to the correct JS file. Turbopack writes such maps.
- The upload skips the maps that no error can use, and says how many. These are the maps in `node_modules`, the maps of CSS and type files, and the empty maps. The maps of the bundler runtime and the Next.js maps with no JS file are also in this group.
- If a build has an `index.html`, the CLI reads the URL path of the scripts from it. Thus Vite `base` and webpack `publicPath` need no `--url-prefix`.
- For a folder in `public/`, for example `public/build` of a Laravel app, the CLI finds the prefix `~/build/`.
- `data` of the upload has two new fields, `release_source` and `skipped`.

### Errors and output

- `deploys new` fails when the answer has no deploy. Before this version, a wrong `--url` with an HTML answer gave `ok: true` and exit code 0.
- `deploys new` refuses an empty `--env`.
- If the server is down, the error gives one short cause, and `next` is `mothtrap doctor`.
- If the server rejects the token, the error names the page of the API tokens, and `next` is `mothtrap auth status`.
- If the URL is not a Mothtrap instance, the list commands tell you to make sure that `--url` is correct.
- If no record has a name of `--fields`, the CLI writes a warning with the correct names.
- `--help` shows the global flags in their own part, after the flags of the command.

## 0.2.1 - 2026-12-23

- The main npm package has the name [`@mothtrap/cli`](https://www.npmjs.com/package/@mothtrap/cli). The command is still `mothtrap`.
- `projects show` no longer shows the connection values of other error trackers. Mothtrap server v0.9.0 does not accept their SDKs.

## 0.2.0 - 2026-12-20

- `auth login` uses the device login on Mothtrap server v0.8.0 or later. You approve the login in a browser.
- `issues assign --to` accepts the email of a member. This needs server v0.8.0 or later.
- On server v0.8.0 or later, the CLI sends project slugs and short ids as you give them.

## 0.1.0 - 2026-12-19

- The first stable release. It has the commands for projects, issues, events, releases, source maps, deploys, agent skills and MCP.

## 0.1.0-beta.1 - 2026-12-19

- The first pre-release. It is a test of the release process.
