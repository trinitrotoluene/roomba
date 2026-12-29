// Stands in for gh in the tests: answers from the JSON file FAKE_GH, and writes down there what was asked of it.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

const path = process.env.FAKE_GH;
const state = JSON.parse(readFileSync(path, "utf8"));
const args = process.argv.slice(2);
const REPO = "repos/trinitrotoluene/roomba";
const save = () => writeFileSync(path, JSON.stringify(state));
const option = (name) => args[args.indexOf(name) + 1];
const digest = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");
const git = (...of) =>
  spawnSync("git", ["--git-dir", state.origin, ...of], { encoding: "utf8" }).stdout.trim();

function fail(message) {
  save();
  console.error(message);
  process.exit(1);
}

function answer(value) {
  save();
  process.stdout.write(typeof value === "string" ? value : JSON.stringify(value));
  process.exit(0);
}

state.calls.push(args.join(" "));
state.leaked ||= Object.keys(process.env).some((name) => name.startsWith("TAURI_"));
if (state.failsAt && args.join(" ").includes(state.failsAt)) fail("HTTP 502");

if (args[0] === "--version") answer(`gh version ${state.version} (2026-01-01)`);

if (args[0] === "api") {
  const method = args.includes("--method") ? option("--method") : "GET";
  const address = args.find((each) => /^(user|users|repos)(\/|$)/.test(each));
  const [plain, query] = address.split("?");
  if (address === "user") {
    answer(`HTTP/2.0 200 OK\nX-Oauth-Scopes: ${state.scopes}\n\n{"login":"${state.login}"}`);
  }
  if (plain.endsWith("/ssh_signing_keys")) answer(state.signingKeys.map((key) => ({ key })));
  if (plain === REPO) answer({ visibility: state.visibility });
  if (plain === `${REPO}/immutable-releases`) {
    if (state.immutable) answer({ enabled: true });
    fail("HTTP 404");
  }
  if (plain === `${REPO}/releases`) answer(state.releases);
  if (plain.startsWith(`${REPO}/releases/`)) {
    const release = state.releases.find(({ id }) => id === Number(basename(plain)));
    if (method === "DELETE") {
      state.releases = state.releases.filter((each) => each !== release);
      answer("");
    }
    if (!release.draft) fail("It is published");
    Object.assign(release, { draft: false, prerelease: true, immutable: true });
    if (state.losesAnswer) fail("connection reset");
    answer(release);
  }
  if (plain.startsWith(`${REPO}/git/ref/tags/`)) {
    const sha = git("rev-parse", `refs/tags/${basename(plain)}`);
    answer({ object: { type: git("cat-file", "-t", sha), sha } });
  }
  if (plain.startsWith(`${REPO}/git/tags/`)) {
    const sha = git("rev-parse", `${basename(plain)}^{commit}`);
    answer({ object: { sha }, verification: { verified: true, reason: "valid" } });
  }
  if (plain === `${REPO}/actions/workflows/release.yml/runs`) {
    const asked = new URLSearchParams(query);
    const runs = state.runs.shift() ?? state.lastRuns;
    const tag = asked.get("branch");
    const sha = git("rev-parse", `refs/tags/${tag}^{commit}`);
    const whole = { id: 7, html_url: "https://example.com/7", event: "push" };
    answer({
      workflow_runs: runs.map((run) => ({ ...whole, head_sha: sha, head_branch: tag, ...run })),
    });
  }
}

if (args[0] === "run" && args[1] === "download") {
  for (const [name, text] of Object.entries(state.files)) {
    writeFileSync(join(option("--dir"), name), text);
  }
  if (state.movesTagTo) git("update-ref", "refs/tags/v9.0.0", state.movesTagTo);
  answer("");
}

if (args[0] === "attestation") {
  if (!state.attested) fail("no attestations found");
  const commit = git("rev-parse", "refs/tags/v9.0.0^{commit}");
  const certificate = {
    buildSignerURI:
      "https://github.com/trinitrotoluene/roomba/.github/workflows/release.yml@refs/tags/v9.0.0",
    sourceRepositoryDigest: commit,
    sourceRepositoryRef: "refs/tags/v9.0.0",
    runInvocationURI: "https://github.com/trinitrotoluene/roomba/actions/runs/7/attempts/1",
    ...state.attested,
  };
  // What gh itself refuses by these.
  if (certificate.sourceRepositoryDigest !== option("--source-digest")) fail("another commit");
  if (certificate.sourceRepositoryRef !== option("--source-ref")) fail("another ref");
  if (!certificate.buildSignerURI.includes(option("--signer-workflow"))) fail("another workflow");
  answer([{ verificationResult: { signature: { certificate } } }]);
}

if (args[0] === "release" && args[1] === "download") {
  const signature = state.lists[args[2]] ?? "";
  answer({ platforms: { "windows-x86_64": { signature } } });
}

if (args[0] === "release" && args[1] === "create") {
  const files = args.slice(3, args.indexOf("--repo"));
  state.notes = readFileSync(option("--notes-file"), "utf8");
  state.list = JSON.parse(readFileSync(files[1], "utf8"));
  const assets = files.map((file) => ({ name: basename(file), digest: `sha256:${digest(file)}` }));
  const isCut = state.stopsUploading;
  state.stopsUploading = false;
  state.releases.push({
    id: 100 + state.calls.length,
    tag_name: args[2],
    draft: args.includes("--draft"),
    prerelease: args.includes("--prerelease"),
    author: { login: state.login },
    assets: isCut ? assets.slice(0, 1) : assets,
  });
  if (isCut) fail("connection reset");
  if (state.changesDraft) assets[0].digest = "sha256:0";
  answer("");
}

fail(`The fake gh doesn't know: ${args.join(" ")}`);
