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
3. Merge the pull request into `main`.
4. Pull `main`. Make sure that the merge commit is the last commit.
5. Tag the merge commit: `git tag v0.1.0-beta.1`.
6. Push the tag: `git push origin v0.1.0-beta.1`.
7. Watch the `Release` workflow on GitHub.

If the `Release` workflow fails before the `host` job, no GitHub release exists. Correct the fault in a pull request. Then remove the tag and push it again on the new commit.

## What CI does

### On each pull request

| Workflow | Job | What it does |
|---|---|---|
| `release.yml` | `plan` | Runs `dist plan`. It makes sure that the config and the workflow agree. It builds nothing (`pr-run-mode = "plan"`). |
| `release-build.yml` | `Release build (x86_64-unknown-linux-musl)` | Runs `dist build` for the target, the same as a release. It writes the binary size and the start time to the job summary. |
| `release-build.yml` | `Release build (aarch64-unknown-linux-musl)` | The same for Linux arm64, on an arm64 runner. |
| `release-build.yml` | `Action pins` | Runs `scripts/check-action-pins.sh`. |

The two build jobs show that the static musl builds work with rustls and ring. The job never fails on the size or on the start time.

### On a tag

`release.yml` runs these jobs in this order:

1. `plan`: reads the tag and makes the build matrix.
2. `build-local-artifacts`: builds one archive for each target on its own runner. Each build uses `cargo-auditable`. The job makes a GitHub artifact attestation for each archive.
3. `build-global-artifacts`: makes the shell installer, the PowerShell installer, the Homebrew formula, `sha256.sum` and the source archive.
4. `host`: makes the GitHub release and uploads all the files.
5. `announce`: ends the run.

The targets and their runners:

| Target | Runner | Archive |
|---|---|---|
| `x86_64-unknown-linux-musl` | `ubuntu-22.04` | `.tar.xz` |
| `aarch64-unknown-linux-musl` | `ubuntu-22.04-arm` | `.tar.xz` |
| `x86_64-apple-darwin` | `macos-15-intel` | `.tar.xz` |
| `aarch64-apple-darwin` | `macos-15` | `.tar.xz` |
| `x86_64-pc-windows-msvc` | `windows-2022` | `.zip` |

Each archive has a `.sha256` file. The installers put the binary in `~/.cargo/bin`.

The workflow publishes nothing to Homebrew, crates.io or npm. Slice C15 adds the crates.io job and the dormant npm job.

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
5. Turn on the Homebrew publish job. The next section gives the steps.

The first release (`v0.1.0-beta.1`) needs only task 1. The other tasks are necessary before `v0.1.0`, because Homebrew gets stable versions only.

`dist` needs no other secret. The GitHub release and the attestations use the `GITHUB_TOKEN` of the workflow.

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

The local build on 2026-12-19 gave a static binary of 6.65 MiB (6,973,616 bytes). The `.tar.xz` archive was 2.05 MiB. `mothtrap --version` started in 1.2 ms (median of 200 runs).

## Known limits

- In `release.yml`, `dist` installs the latest `cargo-auditable` with its installer script. That version is not pinned.
- The shell installer checks the SHA-256 only when `sha256sum` is on the computer. With no `sha256sum`, it writes a message and installs the binary.
- The macOS binaries are not signed. A binary from `curl` or Homebrew runs. Gatekeeper blocks a binary that a browser downloaded.
