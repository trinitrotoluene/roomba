// `pnpm release` from end to end, against a GitHub of our own: git in temporary folders, a fake gh, no key at all.
// What is signed here was signed long ago: the file, the public key and the signatures of src-tauri/src/updates/tests.rs.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmod, copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { release } from "./run.mjs";

const rust = await readFile(
  join(import.meta.dirname, "../../src-tauri/src/updates/tests.rs"),
  "utf8",
);
const constant = (name) => new RegExp(`const ${name}: &str =\\s*"(.+)"`).exec(rust)[1];
const FILE = "an installer";
const NAME = "rumterm-overlay_9.0.0_x64-setup.exe";
const GITHUB = "https://github.com/trinitrotoluene/roomba";
const OWNER = "trinitrotoluene";
// No keys: words that look like the public half of one.
const MINE = "ssh-ed25519 AAAAowner";
const THEIRS = "ssh-ed25519 AAAAsomebodyelse";
const sums = (text) => `${createHash("sha256").update(text).digest("hex")}  ${NAME}\n`;
// The fakes are scripts that Windows can't start by themselves.
const options = { skip: process.platform === "win32" && "needs a system that starts scripts" };

const CARGO = (version) =>
  `[workspace]\nmembers = []\n\n[workspace.package]\nversion = "${version}"\n\n[workspace.dependencies]\nother = "8.0.0"\n`;
const LOCK = (version) =>
  ["other", "rumterm-core", "rumterm-overlay"]
    .map(
      (name) =>
        `[[package]]\nname = "${name}"\nversion = "${name === "other" ? "8.0.0" : version}"\n`,
    )
    .join("\n");

/** A folder at 8.0.0, which is released, with news for the next. `state` is what GitHub holds and does. */
async function begin(t, changes = {}) {
  const base = await mkdtemp(join(tmpdir(), "rumterm-release-test-"));
  t.after(() => rm(base, { recursive: true, force: true }));
  const [root, origin, state] = ["here", "origin.git", "gh.json"].map((name) => join(base, name));
  const env = {
    ...process.env,
    HOME: base,
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_CONFIG_GLOBAL: join(base, "gitconfig"),
    FAKE_GH: state,
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "not for anybody",
  };
  // Git on Windows doesn't keep that a file can be run.
  const sshKeygen = join(base, "ssh-keygen.mjs");
  await copyFile(join(import.meta.dirname, "fakes/ssh-keygen.mjs"), sshKeygen);
  await chmod(sshKeygen, 0o755);
  const git = (...args) => execFileSync("git", args, { cwd: root, env, encoding: "utf8" }).trim();
  await mkdir(root);
  await writeFile(join(base, "mine.pub"), `${MINE} me\n`);
  await writeFile(join(base, "theirs.pub"), `${THEIRS} them\n`);
  await writeFile(join(base, "update.key"), "a file, not a key");
  await writeFile(
    env.GIT_CONFIG_GLOBAL,
    `[user]\n\tname = Owner\n\temail = owner@example.com\n\tsigningkey = ${base}/mine.pub
[gpg]\n\tformat = ssh\n[gpg "ssh"]\n\tprogram = ${sshKeygen}
[url "${origin}"]\n\tinsteadOf = ${GITHUB}.git\n[init]\n\tdefaultBranch = main\n`,
  );
  const put = async (files) => {
    for (const [name, text] of Object.entries(files)) {
      await mkdir(join(root, name, ".."), { recursive: true });
      await writeFile(join(root, name), text);
    }
  };
  git("init", "--quiet", "--bare", origin);
  git("init", "--quiet");
  git("remote", "add", "origin", `${GITHUB}.git`);
  await put({
    ".gitignore": "node_modules/\n",
    "Cargo.toml": CARGO("8.0.0"),
    "Cargo.lock": LOCK("8.0.0"),
    "CHANGELOG.md": "# What's new\n\n## 8.0.0\n\n- Old\n",
    "package.json": '{ "devDependencies": { "@tauri-apps/cli": "2.0.0" } }',
    "node_modules/@tauri-apps/cli/package.json": '{ "version": "2.0.0" }',
    "src-tauri/update-key.pub": constant("TEST_KEY"),
  });
  const commit = (message) => {
    git("add", "--all");
    git("commit", "--quiet", "--message", message);
  };
  commit("8.0.0");
  git("tag", "--sign", "--message", "8.0.0", "v8.0.0");
  await put({
    "CHANGELOG.md":
      "# What's new\n\n## Next\n\n- One that\n  goes on\n- Two\n\n## 8.0.0\n\n- Old\n",
    ".github/workflows/release.yml": "name: Release\n",
    "ui/page.ts": "page\n",
  });
  commit("New things");
  git("push", "--quiet", "origin", "main", "v8.0.0");

  const gh = {
    origin,
    version: "2.89.0",
    login: OWNER,
    scopes: "repo, workflow",
    visibility: "public",
    immutable: true,
    signingKeys: [MINE],
    releases: [
      {
        id: 1,
        tag_name: "v8.0.0",
        draft: false,
        author: { login: OWNER },
        assets: [{ name: "latest.json" }],
      },
    ],
    // The signature in each release's latest.json.
    lists: { "v8.0.0": constant("SIGNED_AS_8") },
    runs: [[], [{ status: "in_progress" }]],
    lastRuns: [{ status: "completed", conclusion: "success" }],
    files: { [NAME]: FILE, SHA256SUMS: sums(FILE) },
    attested: {},
    calls: [],
    ...changes,
  };
  const change = async (what) => {
    const now = JSON.parse(await readFile(state, "utf8"));
    await writeFile(state, JSON.stringify({ ...now, ...what }));
  };
  await writeFile(state, JSON.stringify(gh));

  const it = { base, root, git, put, commit, change, signatures: ["SIGNED"], signed: 0, said: "" };
  it.github = async () => JSON.parse(await readFile(state, "utf8"));
  it.release = async (more = {}, seams = {}) => {
    const folder = await mkdtemp(join(base, "run-"));
    it.said = "";
    const world = {
      root,
      folder,
      env,
      gh: [process.execPath, join(import.meta.dirname, "fakes/gh.mjs")],
      interactive: true,
      say: (text) => (it.said += `${text}\n`),
      sleep: async () => {},
      versionIn: () => "9.0.0",
      sign: async ({ installer, version }) => {
        assert.equal(version, "9.0.0");
        it.signed += 1;
        const name = it.signatures.length > 1 ? it.signatures.shift() : it.signatures[0];
        if (name) await writeFile(`${installer}.sig`, constant(name));
        return Boolean(name);
      },
      ...seams,
    };
    await release(world, {
      version: "9.0.0",
      important: false,
      key: join(base, "update.key"),
      ...more,
    });
  };
  /** It stops, with these words, and nobody can get anything of it. */
  it.stops = async (words, { more, seams, signs = 0 } = {}) => {
    it.signed = 0;
    await assert.rejects(it.release(more, seams), (error) => {
      assert.match(error.message, words);
      return true;
    });
    assert.equal(it.signed, signs);
    const { releases } = await it.github();
    assert.ok(!releases.some((each) => each.tag_name === "v9.0.0" && !each.draft));
  };
  return it;
}

test("a release from its news to its page", options, async (t) => {
  const it = await begin(t);
  await it.release({ important: true });

  const github = await it.github();
  const [, made, ...others] = github.releases;
  assert.equal(others.length, 0);
  assert.deepEqual(
    [made.tag_name, made.draft, made.prerelease, made.assets.map(({ name }) => name)],
    ["v9.0.0", false, true, [NAME, "latest.json", "SHA256SUMS"]],
  );
  assert.deepEqual(github.list.platforms["windows-x86_64"], {
    url: `${GITHUB}/releases/download/v9.0.0/${NAME}`,
    signature: constant("SIGNED"),
  });
  assert.deepEqual([github.list.version, github.list.important], ["9.0.0", true]);
  assert.ok(github.notes.startsWith("- One that goes on\n- Two\n\n## Installing"));
  assert.ok(github.notes.includes(sums(FILE).split(" ")[0]));
  assert.equal(github.leaked, false);

  assert.equal(it.git("log", "--format=%s", "-1", "origin/main"), "9.0.0");
  assert.equal(await readFile(join(it.root, "Cargo.toml"), "utf8"), CARGO("9.0.0"));
  assert.equal(await readFile(join(it.root, "Cargo.lock"), "utf8"), LOCK("9.0.0"));
  assert.match(it.said, /New since v8\.0\.0.*GitHub's workflows\n.*release\.yml.*ui 1/s);
  assert.match(it.said, /Untick "Set as a pre-release"/);

  // Once more is only a reminder.
  await it.release();
  assert.match(it.said, /published already/);
  assert.equal(it.signed, 1);
});

test("it says all that is missing, and changes nothing", options, async (t) => {
  const it = await begin(t, { immutable: false, visibility: "private", signingKeys: [THEIRS] });
  await it.put({ "src-tauri/update-key.pub": "" });
  it.commit("No key");
  it.git("switch", "--quiet", "--create", "other");
  const words =
    /branch main.*GitHub doesn't have.*no public key.*no key at.*type a password.*isn't public.*still be changed.*doesn't know the key/s;
  await it.stops(words, { more: { key: "nowhere" }, seams: { interactive: false } });
  assert.equal(it.git("tag", "--list", "v9.0.0"), "");

  const ready = await begin(t);
  await ready.release({ check: true });
  assert.match(ready.said, /All is ready/);
  assert.equal(ready.git("ls-remote", "--tags", "origin", "v9.0.0"), "");
});

test("it takes no version that isn't new, and none without news", options, async (t) => {
  const it = await begin(t);
  await it.stops(/8\.0\.0 already/, { more: { version: "7.0.0" } });
  await it.put({ "CHANGELOG.md": "# What's new\n\n## 8.0.0\n\n- Old\n" });
  it.commit("No news");
  it.git("push", "--quiet", "origin", "main");
  await it.stops(/nothing about 9\.0\.0/);
});

test(
  "stopped before the push, after the build or halfway through publishing, it goes on",
  options,
  async (t) => {
    const it = await begin(t);
    // The push fails: the commit and the tag are only here.
    it.git("config", "remote.origin.pushurl", join(it.base, "nowhere"));
    await it.stops(/git push/);
    it.git("config", "--unset", "remote.origin.pushurl");

    await it.change({ failsAt: "run download" });
    await it.stops(/v9\.0\.0 is on GitHub and stays/);

    await it.change({ failsAt: null, stopsUploading: true });
    await it.stops(/release create.*may be there/s, { signs: 1 });
    assert.equal((await it.github()).releases.at(-1).draft, true);

    await it.release();
    assert.match(it.said, /Removed the unfinished draft/);
    const { releases } = await it.github();
    assert.deepEqual(
      releases.map((each) => [each.tag_name, each.draft]),
      [
        ["v8.0.0", false],
        ["v9.0.0", false],
      ],
    );
  },
);

test("published although the answer was lost, it signs no second one", options, async (t) => {
  const it = await begin(t, { losesAnswer: true });
  await assert.rejects(it.release(), /isn't sure/);
  await it.release();
  assert.match(it.said, /published already/);
  assert.equal(it.signed, 1);
});

test("an unsigned tag, as of a mistyped passphrase, never leaves", options, async (t) => {
  const it = await begin(t);
  it.git("tag", "--annotate", "--no-sign", "--message", "x", "v9.0.0");
  await it.stops(/same command again:\n {2}git tag -d v9\.0\.0\n/);
  assert.equal(it.git("ls-remote", "--tags", "origin", "v9.0.0"), "");
  it.git("tag", "-d", "v9.0.0");
  await it.release();
  assert.match(it.said, /Published under your name/);
});

test("a tag that was moved, or that somebody else signed, is refused", options, async (t) => {
  const it = await begin(t, { failsAt: "workflows/release.yml/runs" });
  await it.stops(/GitHub doesn't answer/);
  await it.change({ failsAt: null });
  const theirs = ["-c", `user.signingkey=${it.base}/theirs.pub`];
  const tag = [...theirs, "tag", "--sign", "--message", "x", "--force", "v9.0.0"];
  const mine = it.git("rev-parse", "v9.0.0");
  it.git(...tag, "HEAD~1");
  it.git("push", "--quiet", "--force", "origin", "v9.0.0");
  await it.stops(/isn't signed with your key/);
  it.git("update-ref", "refs/tags/v9.0.0", mine);
  await it.stops(/another than here/);

  // Signed by the maintainer, while GitHub's is moved during the build and just before it is published.
  it.git("push", "--quiet", "--force", "origin", "v9.0.0");
  await it.change({ movesTagTo: it.git("rev-parse", "v8.0.0") });
  await it.stops(/another commit/);
  it.git("push", "--quiet", "--force", "origin", "v9.0.0");
  const move = async (what) => {
    await writeFile(`${what.installer}.sig`, constant("SIGNED"));
    it.signed += 1;
    it.git("push", "--quiet", "--force", "origin", "v8.0.0^{}:refs/tags/v9.0.0");
    return true;
  };
  await it.change({ movesTagTo: null });
  await it.stops(/moved just now/, { seams: { sign: move }, signs: 1 });
});

test("only what the release workflow built from that commit is signed", options, async (t) => {
  const it = await begin(t);
  const refused = async (words, what) => {
    const before = await it.github();
    await it.change(what);
    await it.stops(words);
    await it.change(Object.fromEntries(Object.keys(what).map((name) => [name, before[name]])));
  };
  const workflows = `${GITHUB}/.github/workflows`;
  await refused(/doesn't vouch.*no attestations/s, { attested: null });
  await refused(/doesn't vouch/, {
    attested: { buildSignerURI: `${workflows}/check.yml@refs/tags/v9.0.0` },
  });
  await refused(/Another workflow/, {
    attested: { buildSignerURI: `${workflows}/release.yml.other.yml@refs/tags/v9.0.0` },
  });
  await refused(/Another workflow or another run/, {
    attested: { runInvocationURI: `${GITHUB}/actions/runs/71/attempts/1` },
  });
  await refused(/doesn't vouch/, { attested: { sourceRepositoryDigest: "0".repeat(40) } });
  await refused(/isn't the one in SHA256SUMS/, {
    files: { [NAME]: "another", SHA256SUMS: sums(FILE) },
  });
  await refused(/should have made/, {
    files: { [NAME]: FILE, SHA256SUMS: sums(FILE), "more.exe": "" },
  });
  await refused(/hasn't begun/, { runs: [], lastRuns: [{ head_sha: "0".repeat(40) }] });
  await refused(/ended with "failure"/, {
    runs: [],
    lastRuns: [{ status: "completed", conclusion: "failure" }],
  });
  await it.stops(/calls itself "8\.0\.0"/, { seams: { versionIn: () => "8.0.0" } });
});

test("a signature that players' programs wouldn't take is never published", options, async (t) => {
  const it = await begin(t);
  for (const [name, words] of [
    ["SIGNED_BY_ANOTHER", /another key/],
    ["SIGNED_AS_8", /isn't signed as 9\.0\.0/],
    ["SIGNED_WITHOUT_A_VERSION", /isn't signed as 9\.0\.0/],
  ]) {
    it.signatures = [name];
    await it.stops(words, { signs: 1 });
  }
  it.signatures = [null];
  await it.stops(/wasn't signed/, { signs: 3 });
  await it.change({ changesDraft: true });
  it.signatures = [null, "SIGNED"];
  await it.stops(/aren't those that were checked/, { signs: 2 });
});

test("a release of somebody else doesn't hide what changed before it", options, async (t) => {
  const it = await begin(t);
  const theirs = ["-c", `user.signingkey=${it.base}/theirs.pub`];
  it.git(...theirs, "tag", "--sign", "--message", "x", "v8.5.0");
  // The maintainer's own tag, of a version they never released. Somebody else did, with what signature they could find.
  it.git("tag", "--sign", "--message", "x", "v8.6.0");
  // And an older one of the maintainer's under a higher name.
  it.git("update-ref", "refs/tags/v8.7.0", it.git("rev-parse", "v8.0.0"));
  it.git("push", "--quiet", "origin", "v8.5.0", "v8.6.0", "v8.7.0");
  const { releases, lists } = await it.github();
  const more = ["v8.5.0", "v8.6.0", "v8.7.0"].map((tag_name) => ({ ...releases[0], tag_name }));
  const [, old] = Object.entries(lists)[0];
  await it.change({
    releases: [...releases, ...more],
    lists: { ...lists, "v8.5.0": old, "v8.6.0": old, "v8.7.0": old },
  });
  await it.release();
  assert.match(
    it.said,
    /v8\.7\.0 is published, but not.*v8\.6\.0 is.*v8\.5\.0 is.*New since v8\.0\.0/s,
  );
});

test("what others pushed is shown before any of it is on this computer", options, async (t) => {
  const it = await begin(t);
  const mine = it.git("rev-parse", "HEAD");
  const pushOther = async (name) => {
    const now = it.git("rev-parse", "HEAD");
    it.git("reset", "--quiet", "--hard", "origin/main");
    await it.put({ [name]: "changed" });
    it.commit("Theirs");
    it.git("push", "--quiet", "origin", "HEAD:main");
    const theirs = it.git("rev-parse", "HEAD");
    it.git("reset", "--quiet", "--hard", now);
    return theirs;
  };
  const theirs = await pushOther("scripts/release.mjs");
  const words = `Build and release\n.*scripts/release\\.mjs.*git merge --ff-only ${theirs}`;
  await it.stops(new RegExp(words, "s"), { more: { check: true } });
  assert.equal(it.git("rev-parse", "HEAD"), mine);
  assert.equal(it.git("tag", "--list", "v9.0.0"), "");
  it.git("merge", "--quiet", "--ff-only", theirs);

  // Somebody pushes between the commit of a release and its own push.
  it.git("config", "remote.origin.pushurl", join(it.base, "nowhere"));
  await it.stops(/git push/);
  it.git("config", "--unset", "remote.origin.pushurl");
  const later = await pushOther("ui/page.ts");
  await it.stops(/git tag -d v9\.0\.0\n {2}git reset --keep HEAD~1/);
  it.git("tag", "-d", "v9.0.0");
  it.git("reset", "--quiet", "--keep", "HEAD~1");
  it.git("fetch", "--quiet", "origin");
  it.git("merge", "--quiet", "--ff-only", later);

  // With the tag on GitHub, work on main may go on.
  await it.change({ failsAt: "run download" });
  await it.stops(/stays there/);
  await pushOther("ui/other.ts");
  await it.change({ failsAt: null });
  await it.release();
  assert.match(it.said, /Published under your name/);
});
