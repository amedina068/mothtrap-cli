#!/usr/bin/env node
// Makes the npm packages of mothtrap from the dist release archives.
//
// - One platform package for each archive, for example
//   @mothtrap/cli-linux-x64. It holds the binary, and its `os` and `cpu`
//   fields select it. It has no install script.
// - The main package @mothtrap/cli. It holds the launcher of npm/mothtrap/
//   and names the 5 platform packages as optionalDependencies. Its `bin`
//   field gives the command `mothtrap`.
//
// The packages go to target/npm/. The publish workflow uses all 5 archives
// of a GitHub release (--require-all). On your computer, a dist build of one
// target is enough. docs/RELEASING.md has the steps.
//
// Usage: node scripts/build-npm-packages.mjs [--archives DIR] [--out DIR]
//          [--version X.Y.Z] [--require-all] [--smoke]
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const REPOSITORY = { type: "git", url: "git+https://github.com/amedina068/mothtrap-cli.git" };
const HOMEPAGE = "https://github.com/amedina068/mothtrap-cli#readme";
// The name of the main package on npm. The npm token of the owner covers only
// the @mothtrap scope. The command stays `mothtrap`.
const MAIN_PACKAGE = "@mothtrap/cli";
// The folder of the main package in --out.
const MAIN_DIR = "cli";

// The 5 targets of dist-workspace.toml. The Linux binaries are static (musl),
// so they run on glibc and musl. Thus the Linux packages have no `libc`
// field: npm skips a package with `libc` when it cannot find the libc.
const PLATFORMS = [
  { target: "x86_64-unknown-linux-musl", os: "linux", cpu: "x64", label: "Linux x64" },
  { target: "aarch64-unknown-linux-musl", os: "linux", cpu: "arm64", label: "Linux arm64" },
  { target: "x86_64-apple-darwin", os: "darwin", cpu: "x64", label: "macOS x64" },
  { target: "aarch64-apple-darwin", os: "darwin", cpu: "arm64", label: "macOS arm64" },
  { target: "x86_64-pc-windows-msvc", os: "win32", cpu: "x64", label: "Windows x64" },
];

function packageName(platform) {
  return `@mothtrap/cli-${platform.os}-${platform.cpu}`;
}

function fail(message) {
  process.stderr.write(`build-npm-packages: ${message}\n`);
  process.exit(1);
}

function crateVersion() {
  const manifest = fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8");
  const match = manifest.match(/^version = "([^"]+)"$/m);
  if (!match) {
    fail("cannot read the version of Cargo.toml.");
  }
  return match[1];
}

function writeJson(file, value) {
  fs.writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`);
}

// Extracts the binary of one archive into a new temp folder. A .tar.xz
// archive has the folder mothtrap-cli-<target>. A .zip archive has the
// binary at the top.
function extractBinary(archive, platform) {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), "mothtrap-npm-"));
  let binary;
  if (platform.os === "win32") {
    execFileSync("unzip", ["-q", archive, "-d", temp]);
    binary = path.join(temp, "mothtrap.exe");
  } else {
    execFileSync("tar", ["-xJf", archive, "-C", temp]);
    binary = path.join(temp, `mothtrap-cli-${platform.target}`, "mothtrap");
  }
  if (!fs.existsSync(binary)) {
    fail(`${archive} has no binary at the expected path.`);
  }
  return { temp, binary };
}

function buildPlatformPackage(out, platform, archive, version) {
  const dir = path.join(out, `cli-${platform.os}-${platform.cpu}`);
  const file = platform.os === "win32" ? "mothtrap.exe" : "mothtrap";
  const { temp, binary } = extractBinary(archive, platform);
  fs.mkdirSync(path.join(dir, "bin"), { recursive: true });
  fs.copyFileSync(binary, path.join(dir, "bin", file));
  fs.chmodSync(path.join(dir, "bin", file), 0o755);
  fs.rmSync(temp, { recursive: true, force: true });
  fs.copyFileSync(path.join(ROOT, "LICENSE"), path.join(dir, "LICENSE"));
  fs.writeFileSync(
    path.join(dir, "README.md"),
    `# ${packageName(platform)}\n\nThe \`mothtrap\` binary for ${platform.label}. ` +
      `Do not install this package directly. Install the package \`${MAIN_PACKAGE}\`. ` +
      "It selects the binary of your platform.\n",
  );
  writeJson(path.join(dir, "package.json"), {
    name: packageName(platform),
    version,
    description: `The mothtrap binary for ${platform.label}. Install the package ${MAIN_PACKAGE}.`,
    license: "MIT",
    repository: REPOSITORY,
    homepage: HOMEPAGE,
    os: [platform.os],
    cpu: [platform.cpu],
    files: ["bin"],
    preferUnplugged: true,
  });
  return dir;
}

function buildMainPackage(out, version) {
  const dir = path.join(out, MAIN_DIR);
  fs.mkdirSync(path.join(dir, "bin"), { recursive: true });
  fs.copyFileSync(path.join(ROOT, "npm/mothtrap/bin/mothtrap.js"), path.join(dir, "bin/mothtrap.js"));
  fs.chmodSync(path.join(dir, "bin/mothtrap.js"), 0o755);
  fs.copyFileSync(path.join(ROOT, "npm/mothtrap/README.md"), path.join(dir, "README.md"));
  fs.copyFileSync(path.join(ROOT, "LICENSE"), path.join(dir, "LICENSE"));
  writeJson(path.join(dir, "package.json"), {
    name: MAIN_PACKAGE,
    version,
    description: "The client CLI of Mothtrap, the self-hosted error tracker",
    license: "MIT",
    repository: REPOSITORY,
    homepage: HOMEPAGE,
    bugs: { url: "https://github.com/amedina068/mothtrap-cli/issues" },
    keywords: ["mothtrap", "error-tracking", "cli"],
    bin: { mothtrap: "bin/mothtrap.js" },
    files: ["bin"],
    engines: { node: ">=18" },
    optionalDependencies: Object.fromEntries(PLATFORMS.map((platform) => [packageName(platform), version])),
  });
  return dir;
}

// Puts the main package and the platform package of this computer into a
// temp node_modules folder, the same as npm does. Then it runs the launcher
// two times: `--version` must print the version, and an unknown command
// must give exit code 2 (usage error).
function smokeTest(out, version) {
  const platform = PLATFORMS.find((item) => item.os === process.platform && item.cpu === process.arch);
  const source = platform && path.join(out, `cli-${platform.os}-${platform.cpu}`);
  if (!source || !fs.existsSync(source)) {
    fail(`--smoke needs the package of this computer (${process.platform}-${process.arch}).`);
  }
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), "mothtrap-npm-smoke-"));
  const modules = path.join(temp, "node_modules");
  fs.cpSync(path.join(out, MAIN_DIR), path.join(modules, MAIN_PACKAGE), { recursive: true });
  fs.cpSync(source, path.join(modules, packageName(platform)), { recursive: true });
  const launcher = path.join(modules, MAIN_PACKAGE, "bin/mothtrap.js");

  const versionRun = spawnSync(process.execPath, [launcher, "--version"], { encoding: "utf8" });
  const expected = `mothtrap ${version}`;
  if (versionRun.status !== 0 || versionRun.stdout.trim() !== expected) {
    fail(`the launcher printed "${versionRun.stdout.trim()}" with exit code ${versionRun.status}. Expected "${expected}".`);
  }
  const usageRun = spawnSync(process.execPath, [launcher, "no-such-command"], { encoding: "utf8" });
  if (usageRun.status !== 2) {
    fail(`an unknown command gave exit code ${usageRun.status} through the launcher. Expected 2.`);
  }
  fs.rmSync(temp, { recursive: true, force: true });
  process.stdout.write(`Smoke test passed: the launcher ran ${packageName(platform)} and kept the exit code.\n`);
}

const { values } = parseArgs({
  options: {
    archives: { type: "string", default: "target/distrib" },
    out: { type: "string", default: "target/npm" },
    version: { type: "string" },
    "require-all": { type: "boolean", default: false },
    smoke: { type: "boolean", default: false },
  },
});

const version = values.version ?? crateVersion();
if (!/^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$/.test(version)) {
  fail(`the version is not X.Y.Z or X.Y.Z-suffix: ${version}`);
}
const archives = path.resolve(values.archives);
const out = path.resolve(values.out);
if (ROOT === out || ROOT.startsWith(`${out}${path.sep}`)) {
  fail(`--out must not contain the repo: ${out}`);
}
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });

const built = [];
for (const platform of PLATFORMS) {
  const extension = platform.os === "win32" ? ".zip" : ".tar.xz";
  const archive = path.join(archives, `mothtrap-cli-${platform.target}${extension}`);
  if (!fs.existsSync(archive)) {
    if (values["require-all"]) {
      fail(`the archive is missing: ${archive}`);
    }
    process.stderr.write(`No archive for ${platform.target}. The script skips ${packageName(platform)}.\n`);
    continue;
  }
  built.push(buildPlatformPackage(out, platform, archive, version));
}
if (built.length === 0) {
  fail(`${archives} has no release archive. Run dist build first.`);
}
built.push(buildMainPackage(out, version));

for (const dir of built) {
  process.stdout.write(`${path.relative(process.cwd(), dir)}\n`);
}
if (values.smoke) {
  smokeTest(out, version);
}
