# CI jobs and failures

The facts of mothtrap-cli 0.3.0 for the CI job of the release workflow: a GitLab CI job, the install of the CLI, and the exit codes of each step.

## Install the CLI in CI

The shell installer puts the binary in `~/.cargo/bin`. Pin the version, so that the CLI and its skills do not change between runs.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/amedina068/mothtrap-cli/releases/download/v0.3.0/mothtrap-cli-installer.sh | sh
export PATH="$HOME/.cargo/bin:$PATH"
mothtrap --version
```

## GitLab CI job

Put `MOTHTRAP_TOKEN` in the CI/CD variables of the GitLab project, as a masked variable. Do not put it in `.gitlab-ci.yml`.

```yaml
release:
  stage: deploy
  image: node:22
  rules:
    - if: $CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH
  variables:
    MOTHTRAP_URL: https://errors.example.com
    MOTHTRAP_PROJECT: shop
    VITE_MOTHTRAP_RELEASE: $CI_COMMIT_SHA
  script:
    - |
      curl --proto '=https' --tlsv1.2 -LsSf https://github.com/amedina068/mothtrap-cli/releases/download/v0.3.0/mothtrap-cli-installer.sh | sh
      export PATH="$HOME/.cargo/bin:$PATH"
      npm ci
      npm run build
      mothtrap sourcemaps upload dist --release "$CI_COMMIT_SHA" --dry-run
      mothtrap sourcemaps upload dist --release "$CI_COMMIT_SHA" --delete-after
      ./scripts/deploy.sh
      mothtrap deploys new --release "$CI_COMMIT_SHA" --env production --name "$CI_JOB_NAME" --deploy-url "$CI_JOB_URL"
```

`deploys new` reads `CI_COMMIT_SHA` and `CI_PROJECT_PATH`. A project in a GitLab subgroup has a path such as `group/sub/name`. The CLI then sends no repository and writes a warning. The deploy still works.

## Other CI systems

- Bitbucket Pipelines: the CLI reads `BITBUCKET_COMMIT` and `BITBUCKET_REPO_FULL_NAME`.
- CircleCI: the CLI reads `CIRCLE_SHA1`, and `CIRCLE_PROJECT_USERNAME` with `CIRCLE_PROJECT_REPONAME`.
- Another CI: the CLI reads git. If the job has no git folder, add `--commit` and `--repository`.

```sh
mothtrap deploys new --release "$(git rev-parse HEAD)" --env staging --commit "$(git rev-parse HEAD)" --repository acme/shop
```

## Exit codes of each step

| Step | Code | Cause | Fix |
|---|---|---|---|
| Each step | 10 | No token. | Set `MOTHTRAP_TOKEN` in the env of the job. |
| Each step | 10 | The code is `url_not_confirmed`: the URL comes only from `.mothtrap.json`. | Set `MOTHTRAP_URL` in the env of the job. |
| Each step | 11 | The server rejected the token, or the token expired. | Ask the user for a new token. |
| Each step | 12 | The token has no `releases:write` ability. | Ask the user for a token with this ability. |
| Each step | 13 | The organization role of the user is too low. | Tell the user. |
| Each step | 22 | No project. | Set `MOTHTRAP_PROJECT` or add `--project`. |
| `sourcemaps upload` | 20 | A bad map, a map larger than 48 MiB, or a `413` from a proxy. | Read `errors`. [bundlers.md](bundlers.md) has the fixes. |
| `sourcemaps upload` | 21 | The project does not exist. | Check `MOTHTRAP_PROJECT`. |
| `sourcemaps upload` | 40 | No build folder, no `.map` file in the paths, or a file that the CLI cannot read. | Check the build folder and the bundler config. |
| `deploys new` | 20 | The server refused a value. | Each item of `errors` names the flag. |
| `deploys new` | 21 | The project does not exist. | Check `MOTHTRAP_PROJECT`. |
| `deploys new` | 33 | The server is older than v0.7.0. | Tell the user the minimum server version. Remove the step until the server is upgraded. |
| Each step | 30, 31, 32 | A server error, a network error, or a rate limit after 3 tries. | Retry one time. For `deploys new`, retry with `--id` and `data.client_id`. |

A failed group of `sourcemaps upload` keeps its maps on the disk. After a `422` or a `413`, the next groups go on. After another error, they stop and get `status: not_sent`. To retry, run the same command again. The server replaces a map with the same name.
<!-- mothtrap-cli-version: 0.3.0 sha256: edc0d001a62bcb89bf7dd80a129a1e2d7e5e8b9a1948d35f7341712bcc1cebbb -->
