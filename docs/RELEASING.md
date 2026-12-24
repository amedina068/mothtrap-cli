# Releasing mothtrap-cli

This file describes how a release of the `mothtrap` binary works. It also gives the tasks of the owner before the first release. Section 8 of [PLAN.md](PLAN.md) is the release plan.

`dist` (cargo-dist) 0.34.0 makes the release. `dist-workspace.toml` is its config. `dist generate` writes `.github/workflows/release.yml` from that file.

## Tag format

- A stable release has the tag `vX.Y.Z`, for example `v0.1.0`.
- A pre-release has a suffix, for example `v0.1.0-beta.1`. GitHub marks it as a pre-release.
- The tag version must be equal to `version` in `Cargo.toml`. If they are not equal, `dist` stops.
- The first tag is `v0.1.0-beta.1`. The second tag is `v0.1.0`.

## Make a release

Only the owner pushes a tag.

1. Make a pull request that sets `version` in `Cargo.toml` to the new version.
2. In the same pull request, run `cargo xtask skills`. A version change changes the marker of each skill file.
3. In `CHANGELOG.md`, replace `## Unreleased` with `## X.Y.Z - YYYY-MM-DD`. `dist` puts this section in the GitHub release.
4. Merge the pull request into `main`.
5. Pull `main`. Make sure that the merge commit is the last commit.
6. Tag the merge commit: `git tag vX.Y.Z`.
7. Push the tag: `git push origin vX.Y.Z`.
8. Watch the `Release` workflow on GitHub.

If the `Release` workflow fails before the `host` job, no GitHub release exists. Correct the fault in a pull request. Then remove the tag and push it again on the new commit.

## What CI does

### On each pull request

| Workflow | Job | What it does |
|---|---|---|
| `release.yml` | `plan` | Runs `dist plan`. It makes sure that the config and the workflow agree. It builds nothing (`pr-run-mode = "plan"`). |
| `release-build.yml` | `Release build (x86_64-unknown-linux-musl)` | Runs `dist build` for the target, the same as a release. It writes the binary size and the start time to the job summary. |
| `release-build.yml` | `Release build (aarch64-unknown-linux-musl)` | The same for Linux arm64, on an arm64 runner. |
| `release-build.yml` | `Crate package` | Lists the files of the crate. Then it runs `cargo publish --dry-run`. |
| `release-build.yml` | `Action pins` | Runs `scripts/check-action-pins.sh`. |

The two build jobs show that the static musl builds work with rustls and ring. The job never fails on the size or on the start time. Each build job also makes the npm packages from its archive and runs the launcher (`--smoke`).

### On a tag

`release.yml` runs these jobs in this order:

1. `plan`: reads the tag and makes the build matrix.
2. `build-local-artifacts`: builds one archive for each target on its own runner. Each build uses `cargo-auditable`. The job makes a GitHub artifact attestation for each archive.
3. `build-global-artifacts`: makes the shell installer, the PowerShell installer, the Homebrew formula, `sha256.sum` and the source archive.
4. `host`: makes the GitHub release and uploads all the files.
5. `announce`: ends the dist part of the run.
6. `custom-publish`: calls `publish.yml`. The next section describes it.

The targets and their runners:

| Target | Runner | Archive |
|---|---|---|
| `x86_64-unknown-linux-musl` | `ubuntu-22.04` | `.tar.xz` |
| `aarch64-unknown-linux-musl` | `ubuntu-22.04-arm` | `.tar.xz` |
| `x86_64-apple-darwin` | `macos-15-intel` | `.tar.xz` |
| `aarch64-apple-darwin` | `macos-15` | `.tar.xz` |
| `x86_64-pc-windows-msvc` | `windows-2022` | `.zip` |

Each archive has a `.sha256` file. The installers put the binary in `~/.cargo/bin`.

The Homebrew job is off. The section "Turn on the Homebrew publish job" gives the steps.

### The publish workflow

`release.yml` calls `.github/workflows/publish.yml` after the GitHub release exists. The `post-announce-jobs` key of `dist-workspace.toml` adds this call. dist does not write `publish.yml`, so you can edit it.

| Job | Gate | What it does |
|---|---|---|
| `check` | None | Makes sure that the tag is `vX.Y.Z` or `vX.Y.Z-suffix` and names the version of `Cargo.toml`. Makes sure that the tagged commit is on `main`. |
| `crates-io` | `CRATES_PUBLISH_READY` is `true` | Gets a short-lived token with crates.io trusted publishing. Then it runs `cargo publish -p mothtrap-cli`. Environment `crates-io`. |
| `npm-pack` | None | Downloads the 5 archives of the release and checks their SHA-256. Then it makes and packs the 6 npm packages. |
| `npm` | `NPM_PUBLISH_READY` is `true` | Publishes the 6 packages with npm trusted publishing and `--provenance`. Environment `npm`. |

- A job with a gate is skipped until the owner sets its repo variable to `true`. A skipped job does not fail the run.
- `npm-pack` runs for each release. Thus a fault in the npm packages shows before npm is on.
- The workflow runs for stable and pre-release tags. A pre-release version gets the npm dist-tag `next`. A stable version gets `latest`.
- If a version is already on the registry, the job skips it. Thus you can run the failed jobs again.
- The repo has no crates.io token and no npm token. The publish jobs get an OIDC token (`id-token: write`). No other job gets it.
- If a publish job fails, the GitHub release stays. Correct the fault, then run the failed jobs of the `Release` workflow again.

### The npm packages

The 6 npm packages are in the scope `@mothtrap`. The npm token of the owner covers only this scope. Thus the main package is `@mothtrap/cli`, not `mothtrap`. The command stays `mothtrap`.

| Package | Contents |
|---|---|
| `@mothtrap/cli` | The launcher `bin/mothtrap.js`. Its `bin` field gives the command `mothtrap`. Its `optionalDependencies` name the 5 platform packages with the same version. |
| `@mothtrap/cli-linux-x64` | `bin/mothtrap` of `x86_64-unknown-linux-musl`. `os: linux`, `cpu: x64`. |
| `@mothtrap/cli-linux-arm64` | `bin/mothtrap` of `aarch64-unknown-linux-musl`. `os: linux`, `cpu: arm64`. |
| `@mothtrap/cli-darwin-x64` | `bin/mothtrap` of `x86_64-apple-darwin`. `os: darwin`, `cpu: x64`. |
| `@mothtrap/cli-darwin-arm64` | `bin/mothtrap` of `aarch64-apple-darwin`. `os: darwin`, `cpu: arm64`. |
| `@mothtrap/cli-win32-x64` | `bin/mothtrap.exe` of `x86_64-pc-windows-msvc`. `os: win32`, `cpu: x64`. |

- No package has an install script. npm installs only the platform package that matches `os` and `cpu`.
- The Linux binaries are static (musl). They run on glibc and on musl. Thus the Linux packages have no `libc` field. npm skips a package with a `libc` field when it cannot find the libc of the computer.
- The launcher finds the platform package with `require.resolve`, runs the binary, and returns its exit code.
- Users install with `npm install --global @mothtrap/cli`. To run one command with no install, they use `npx @mothtrap/cli --version`.
- `scripts/build-npm-packages.mjs` makes the packages from the archives. `npm/mothtrap/` has the launcher and the README of the main package. The script writes the main package to `target/npm/cli/`. The repo has no binaries.

### cargo binstall

`[package.metadata.binstall]` in `Cargo.toml` points to the archives of the GitHub release. When the crate is on crates.io, `cargo binstall mothtrap-cli` downloads the archive of the user's target. It compiles nothing. The archives have no minisign signature, so `cargo binstall --only-signed` refuses them.

### Check a release file

A user checks the attestation of a downloaded archive with this command:

```sh
gh attestation verify mothtrap-cli-x86_64-unknown-linux-musl.tar.xz --repo amedina068/mothtrap-cli
```

`cargo audit bin` reads the dependency list inside the binary:

```sh
cargo audit bin ~/.cargo/bin/mothtrap
```

## Owner tasks before the first release

These tasks are outside the repo. No agent can do them.

1. Add a tag ruleset to `amedina068/mothtrap-cli`. Only the owner can create, change or remove `v*` tags.
2. Create the public repo `amedina068/homebrew-tap`. Give it a `README.md`, so that it has a `main` branch.
3. Create a fine-grained personal access token. Give it `Contents: Read and write` on `amedina068/homebrew-tap` only.
4. Add the token to `amedina068/mothtrap-cli` as the Actions secret `HOMEBREW_TAP_TOKEN`.
5. Turn on the Homebrew publish job. The section "Turn on the Homebrew publish job" gives the steps.
6. Turn on the crates.io job. The section "Turn on the crates.io job" gives the steps.
7. Later (decision D5 of the plan): turn on the npm job. The section "Turn on the npm job" gives the steps.
8. Add an Anthropic API key to `amedina068/mothtrap-cli` as the Actions secret `ANTHROPIC_API_KEY`. The skill eval (`skill-eval.yml`) uses it. Without it, the eval skips and the job passes with a warning. A run costs less than 0.10 USD.
9. Create the label `skill-eval` in the repo. Add it to a pull request to run the skill eval on that pull request.

The first release (`v0.1.0-beta.1`) needs only task 1. Tasks 2 to 6 are necessary before `v0.1.0`. Homebrew gets stable versions only. v0.1.0 does not need task 7. Tasks 8 and 9 are for the skill eval of the checklist (section 8.1 of the plan).

`dist` needs no other secret. The GitHub release and the attestations use the `GITHUB_TOKEN` of the workflow.

## Turn on the crates.io job

The `crates-io` job of `publish.yml` is off until the repo variable `CRATES_PUBLISH_READY` is `true`. crates.io accepts a trusted publisher only for a crate that exists. Thus the first version goes up by hand.

1. On crates.io, log in with the GitHub account `amedina068`.
2. Create an API token with the scope `publish-new`, for the crate `mothtrap-cli` only. Give it a short expiry.
3. Check out the first release tag. Then run `cargo publish --locked -p mothtrap-cli` with the token. This step reserves the name.
4. Revoke the API token.
5. Open the settings of the crate `mothtrap-cli` on crates.io. Add a trusted publisher:
   - Publisher: GitHub.
   - Repository owner: `amedina068`.
   - Repository name: `mothtrap-cli`.
   - Workflow filename: `release.yml`.
   - Environment: `crates-io`.
6. In the GitHub repo settings, open "Environments" and create the environment `crates-io`:
   - Add the owner as a required reviewer.
   - Under "Deployment branches and tags", allow only tags that match `v*`.
7. In the GitHub repo settings, open "Secrets and variables", then "Actions", then "Variables". Add the repository variable `CRATES_PUBLISH_READY` with the value `true`.

The workflow filename is `release.yml`, not `publish.yml`. crates.io reads the `workflow_ref` claim of the OIDC token. That claim names the workflow that started the run.

If the first version is on crates.io from step 3, the job of that tag skips it. The next tag publishes through the job.

`cargo publish` builds the files of the `include` list of `Cargo.toml`. If a new build file is outside that list, the `Crate package` job of `release-build.yml` fails.

## Turn on the npm job

The `npm` job of `publish.yml` is off until the repo variable `NPM_PUBLISH_READY` is `true`. Do these steps after a release with the `npm-pack` job.

The 6 packages are `@mothtrap/cli-linux-x64`, `@mothtrap/cli-linux-arm64`, `@mothtrap/cli-darwin-x64`, `@mothtrap/cli-darwin-arm64`, `@mothtrap/cli-win32-x64` and `@mothtrap/cli`.

Status: the owner did steps 1 to 3 for v0.2.0. Version 0.2.0 of the 6 packages is on npm. The owner published the tarballs by hand. The tarball of `@mothtrap/cli` 0.2.0 is the CI tarball of the old main package `mothtrap`, packed again with the new name. On 2026-12-22 the owner did steps 4 to 6: the trusted publishers, the `npm` environment and `NPM_PUBLISH_READY=true`. v0.2.1 is the first release that the `npm` job publishes. A new npm trusted publisher expires if it has no successful publish within 2 days.

1. On npmjs.com, create the organization `mothtrap`. `mothtrap-js` uses the same organization.
2. Download the artifact `npm-packages` of the `npm-pack` job. It has the 6 tarballs of the release.
3. npm accepts a trusted publisher only for a package that exists. Thus publish each tarball one time by hand. Use `npm publish <file> --access public`. Publish the 5 platform packages first, then `@mothtrap/cli`.
4. For each of the 6 packages, add a trusted publisher in the package settings on npmjs.com:
   - Provider: GitHub Actions.
   - Organization or user: `amedina068`.
   - Repository: `mothtrap-cli`.
   - Workflow filename: `release.yml`.
   - Environment name: `npm`.
5. In the GitHub repo settings, open "Environments" and create the environment `npm`:
   - Add the owner as a required reviewer.
   - Under "Deployment branches and tags", allow only tags that match `v*`.
6. In the GitHub repo settings, open "Secrets and variables", then "Actions", then "Variables". Add the repository variable `NPM_PUBLISH_READY` with the value `true`.

The workflow filename is `release.yml`, not `publish.yml`. npm reads the workflow that started the run, not the called workflow.

The repo has no npm token. The `npm` job gets a short-lived token through OIDC, and npm adds a provenance attestation to each version. A new trusted publisher expires if it publishes nothing in 2 days. If it expires, add it again.

## Turn on the Homebrew publish job

The Homebrew job is off. Each release has the formula `mothtrap.rb` as a release file, but `dist` does not push it to the tap.

Do these steps after owner tasks 2 to 4:

1. In `dist-workspace.toml`, change `publish-jobs = []` to `publish-jobs = ["homebrew"]`.
2. Run `dist generate`.
3. Run `scripts/check-action-pins.sh`. If it fails, pin the new actions (next section).
4. Make a pull request with the two changed files.

When the job is on, a stable tag pushes `Formula/mothtrap.rb` to the tap. A pre-release tag does not push the formula. A user then installs with `brew install amedina068/tap/mothtrap`.

## Change the release config

Do not edit `release.yml` by hand. `dist plan` compares the file with the config. If they differ, the `plan` job fails.

1. Edit `dist-workspace.toml`.
2. Run `dist generate`.
3. Run `dist plan`.
4. Run `scripts/check-action-pins.sh`.
5. Commit `dist-workspace.toml` and `release.yml` together.

### Pin or re-pin the actions of release.yml

Each action in each workflow is pinned to a full commit SHA. For the hand-written workflows, the version comment is on the `uses:` line. `dist` writes no comments into `release.yml`. Thus the SHAs and their version comments are in the `[dist.github-action-commits]` table of `dist-workspace.toml`. `dist generate` writes these SHAs into `release.yml`.

To change the version of an action, do these steps:

1. Find the commit of the new tag. For an annotated tag, read the commit of the tag object:

   ```sh
   gh api repos/actions/checkout/git/ref/tags/v7.0.1 --jq '.object.type + " " + .object.sha'
   gh api repos/actions/checkout/git/tags/<tag-object-sha> --jq .object.sha
   ```

2. In `[dist.github-action-commits]`, change the SHA and the version comment.
3. Run `dist generate`.
4. Run `scripts/check-action-pins.sh`.

If `release.yml` has an action that is not in the table, `dist generate` writes a tag, for example `@v6`. Then the check script fails. Add the action to the table, and do the steps again.

`release.yml` calls `publish.yml` with `uses: $/.github/workflows/publish.yml`. `$/` is the GitHub syntax for a workflow of the same repo. It needs no SHA. The actions in `publish.yml` have the version comment on the `uses:` line, the same as the other hand-written workflows.

### Upgrade dist

1. Download the new `dist` release. Make sure that the SHA-256 of the archive is correct.
2. Run `dist init`. It changes `cargo-dist-version` and writes `release.yml` again.
3. `dist init` writes its own comments into `dist-workspace.toml`. Use `git diff` to put back the comments of this repo.
4. In `release-build.yml`, change the two `dist-sha256` values to the values of the new `.sha256` files.
5. Do the steps of "Change the release config".

## Build a release archive on your computer

You need `dist` and `cargo-auditable`. Put both in your `PATH`.

1. Install the musl target: `rustup target add x86_64-unknown-linux-musl`.
2. Install `musl-tools`. If you cannot install it, set `CC_x86_64_unknown_linux_musl=gcc`.
3. Run `dist build --artifacts=local --target=x86_64-unknown-linux-musl`.
4. Find the archive in `target/distrib/` and the binary in `target/x86_64-unknown-linux-musl/dist/`.

To make the npm packages from this archive, run the next command. `--smoke` runs the launcher with the binary of this computer.

```sh
node scripts/build-npm-packages.mjs --smoke
for dir in target/npm/*/; do npm pack --dry-run "$dir"; done
```

The script skips a target that has no archive. The packages go to `target/npm/`.

The local build on 2026-12-19 gave a static binary of 6.65 MiB (6,973,616 bytes). The `.tar.xz` archive was 2.05 MiB. `mothtrap --version` started in 1.2 ms (median of 200 runs).

## Known limits

- In `release.yml`, `dist` installs the latest `cargo-auditable` with its installer script. That version is not pinned.
- The shell installer checks the SHA-256 only when `sha256sum` is on the computer. With no `sha256sum`, it writes a message and installs the binary.
- The npm launcher adds the start time of Node to each call of `mothtrap`.
- The launcher test (`--smoke`) runs only on Linux x64 and arm64. The macOS and Windows packages get no run test before the publish.
- The macOS binaries are not signed. A binary from `curl` or Homebrew runs. Gatekeeper blocks a binary that a browser downloaded.
