// The steps of `pnpm release`. Each run looks at how far the last one came, and checks everything again before it signs.
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { describeChanges } from "./changes.mjs";
import { checkSignature } from "./signature.mjs";
import { atVersion, listOf, newsOf, notesOf, versionOf, VERSIONED } from "./texts.mjs";
import { compare, need, printable, Stop, tools } from "./tools.mjs";

const REPO = "trinitrotoluene/roomba";
const OWNER = REPO.split("/")[0];
const PAGE = `https://github.com/${REPO}`;
const WORKFLOW = `${REPO}/.github/workflows/release.yml`;
const ORIGIN = new RegExp(`^(https://github\\.com/|git@github\\.com:)${REPO}(\\.git)?/?$`);
const KEY = "src-tauri/update-key.pub";
/** The program takes no larger one (crates/core/src/updates/fetch.rs). */
const LARGEST = 50 * 1024 * 1024;
const LIST = "latest.json";
const SUMS = "SHA256SUMS";

/** GitHub's page that compares two commits leaves out the rest. */
const MOST_COMPARED = 300;

const SECOND = 1000;
/** For the build to begin, and to end: longer than the workflow's own limits. */
const TO_BEGIN = 10 * 60 * SECOND;
const TO_END = 3 * 60 * 60 * SECOND;
const BETWEEN_LOOKS = 20 * SECOND;

export async function release(world, wanted) {
  const { version } = wanted;
  const run = {
    ...world,
    ...tools(world),
    ...wanted,
    tag: `v${version}`,
    installer: `rumterm-overlay_${version}_x64-setup.exe`,
    say: (text) => world.say(printable(text)),
    done: (what) => world.say(printable(`  ok  ${what}`)),
    // Where it stands, for whoever reads why it stopped.
    stands: "Nothing was changed on GitHub.",
  };
  world.say(`RumTerm Overlay ${version}\n`);
  try {
    await steps(run);
  } catch (error) {
    if (!(error instanceof Stop)) throw error;
    throw new Stop(error.message, `\n${run.stands}`);
  }
}

async function steps(run) {
  const { say, version, tag } = run;
  const found = await prepare(run);
  const ours = found.releases.filter((each) => each.tag_name === tag);
  const published = ours.find((each) => !each.draft);
  if (published) {
    isWhole(run, published);
    say(`\n${version} is published already, so there is nothing to sign.`);
    whatIsLeft(run, published);
    return;
  }
  if (run.check) {
    say(`\nAll is ready for: pnpm release ${version}`);
    return;
  }

  if (!found.remote.has(tag)) await tagAndPush(run, found);
  run.stands = `Nothing is published. ${tag} is on GitHub and stays there: once this is mended, the same command goes on from it.`;
  const { commit } = checkTag(run);
  const tagged = { commit, publicKey: publicKeyFor(run, commit) };
  showChanges(run, found, tagged);

  const build = await waitForBuild(run, tagged);
  const { file, hash } = await fetchAndCheck(run, tagged, build);
  const signature = await signIt(run, tagged, file);
  await publish(run, { ...tagged, hash, signature });
}

/** Whether all is there. It says everything that is missing, not only the first. */
async function prepare(run) {
  const { git, gh, root, version, tag } = run;
  const problems = [];
  const check = (holds, what, mend) => {
    if (!holds) problems.push(mend ? `${what}\n     ${mend}` : what);
    return Boolean(holds);
  };
  const setting = (...args) => git.attempt("config", "--get", ...args).out;

  // Git and this folder.
  const gitVersion = /(\d+\.\d+)/.exec(git.run("--version"))?.[1] ?? "0.0";
  check(compare(`${gitVersion}.0`, "2.34.0") >= 0, "Git is too old to sign.", "Install a new one.");
  const isOurs = ORIGIN.test(setting("remote.origin.url"));
  need(isOurs, `This folder isn't a copy of ${PAGE}.`, "Go to the one that is.");
  const isMain = check(
    git.attempt("symbolic-ref", "--short", "HEAD").out === "main",
    "This isn't the branch main.",
    "git switch main",
  );
  const changed = git.run("status", "--porcelain");
  check(
    !changed,
    "There are changes here that aren't committed.",
    "Commit them, or take them back: git status",
  );
  const main = "+refs/heads/main:refs/remotes/origin/main";
  git.run("fetch", "--quiet", "--no-tags", "origin", main);
  const remote = tagsOf(git.run("ls-remote", "--tags", "origin"));
  const isTagged = remote.has(tag);
  const localTag = git.attempt("rev-parse", "--verify", "--quiet", `refs/tags/${tag}`).out;
  // Once the tag is there, all goes by that, and work on main may go on.
  if (!isTagged) {
    if (isMain) lookBeforeTaking(run, localTag);
    check(
      onlyOurCommit(git, version),
      "There are commits here that GitHub doesn't have.",
      "git push origin main",
    );
  }

  // What the version is.
  const files = await versioned(root);
  const now = versionOf(files["Cargo.toml"]);
  const next = atVersion(files, version);
  if (!isTagged) {
    check(now && compare(version, now) >= 0, `Cargo.toml is at ${now} already.`, "Say a higher.");
    check(
      versionOf(next["Cargo.toml"]) === version && newsOf(next["CHANGELOG.md"], version).length,
      `CHANGELOG.md has nothing about ${version}.`,
      'Under a heading "## Next" write a line "- …" for each thing that is new to a player. Commit and push it.',
    );
    const higher = [...remote.keys()]
      .map(plain)
      .filter((each) => each && compare(each, version) > 0);
    check(!higher.length, `There is a higher tag already: v${higher[0]}.`, "Say a higher version.");
    if (localTag && git.run("rev-parse", `${tag}^{commit}`) !== git.run("rev-parse", "HEAD")) {
      check(false, `There is a ${tag} here, of another commit.`, `git tag -d ${tag}`);
    }
  }

  // Whose signature is on the tag.
  const signer = await tagSigner(setting);
  check(
    signer.key,
    "Git doesn't know which SSH key signs tags.",
    "git config --global gpg.format ssh   and   git config --global user.signingkey <the .pub file>",
  );
  check(setting("user.name") && setting("user.email"), "Git doesn't know your name and address.");
  if (signer.key) {
    run.signers = join(run.folder, "signers");
    await writeFile(run.signers, `owner namespaces="git" ${signer.key}\n`);
  }

  // The key for updates, and what signs with it.
  const publicKey = (await readFile(join(root, KEY), "utf8")).trim();
  check(
    publicKey,
    `The program has no public key: ${KEY} is empty.`,
    "Your guide, one-time setup.",
  );
  check(
    existsSync(run.key) && !run.key.endsWith(".pub"),
    `There is no key at ${run.key}.`,
    "Put it there, or say where it is: --key <file>",
  );
  check(await hasTauri(root), "The tools here aren't those of this version.", "pnpm install");
  check(run.interactive, "Nobody could type a password here.", "Run it in a terminal of your own.");

  const releases = askGitHub(gh, signer.key, check);

  if (problems.length) {
    const list = problems.map((problem) => `  -  ${problem}`).join("\n");
    throw new Stop(`This is missing:\n\n${list}`);
  }
  const newest = releases
    .filter((each) => !each.draft)
    .map((each) => plain(each.tag_name))
    .filter((each) => each && compare(each, version) > 0);
  need(!newest.length, `${newest[0]} is published already.`, "Say a higher version.");
  run.done("Here: main, nothing uncommitted, nothing that GitHub lacks");
  run.done(`GitHub: signed in as ${OWNER}, releases can't be changed once published`);
  run.done("Your keys: the one for tags, which GitHub knows, and the one for updates");
  return { releases, remote, files, next, now };
}

/** The rest of what is needed, as far as GitHub knows. Gives the releases, drafts too. */
function askGitHub(gh, signingKey, check) {
  let old;
  try {
    old = /(\d+\.\d+\.\d+)/.exec(gh.run("--version"))?.[1];
  } catch {
    check(false, "GitHub's command-line tool isn't here.", "winget install GitHub.cli");
    return [];
  }
  // The first that can ask for the tag a file was built from.
  check(old && compare(old, "2.68.0") >= 0, "gh is too old.", "winget upgrade GitHub.cli");
  const signIn = "gh auth login --hostname github.com --web --scopes workflow";
  const user = gh.attempt("api", "--include", "user");
  if (!check(user.ok, "gh isn't signed in, or GitHub doesn't answer.", signIn)) return [];
  const login = JSON.parse(user.out.slice(user.out.search(/^\{/m))).login;
  if (!check(login === OWNER, `gh is signed in as ${login}, not ${OWNER}.`, signIn)) return [];
  const scopes = /^x-oauth-scopes:(.*)$/im.exec(user.out)?.[1].trim();
  check(
    !scopes || scopes.split(/,\s*/).includes("workflow"),
    "gh may not release what has changed workflows in it.",
    "gh auth refresh --hostname github.com --scopes workflow",
  );
  const { visibility } = gh.json(`repos/${REPO}`);
  check(
    visibility === "public",
    "The repository isn't public, so GitHub doesn't vouch for what it builds.",
  );
  const fixed = gh.attempt("api", `repos/${REPO}/immutable-releases`);
  check(
    fixed.ok && JSON.parse(fixed.out).enabled,
    "Published releases could still be changed.",
    `${PAGE}/settings, under Releases: "Enable release immutability"`,
  );
  if (signingKey) {
    const known = gh.json(`users/${OWNER}/ssh_signing_keys?per_page=100`);
    check(
      known.some(({ key }) => key.split(" ").slice(0, 2).join(" ") === signingKey),
      "GitHub doesn't know the key that signs your tags, so it wouldn't call them verified.",
      "https://github.com/settings/ssh/new, with Key type: Signing Key",
    );
  }
  return gh.json(`repos/${REPO}/releases?per_page=100`);
}

/** What came to GitHub since would run on this computer, beside the key: this command itself, and Tauri's signer. So the
 *  owner sees it before it is here, shown by what they had already. */
function lookBeforeTaking(run, localTag) {
  const { git, version, tag } = run;
  const [theirs, base] = [
    git.run("rev-parse", "refs/remotes/origin/main"),
    git.run("merge-base", "HEAD", "refs/remotes/origin/main"),
  ];
  if (base === theirs) return;
  const isAhead = base !== git.run("rev-parse", "HEAD");
  // Somebody pushed while the last run made its commit and tag.
  need(
    !isAhead || !onlyOurCommit(git, version),
    "While the last run was at it, GitHub got other commits, so its own never went there.",
    `Take it back, then run the same command again:\n${localTag ? `  git tag -d ${tag}\n` : ""}  git reset --keep HEAD~1`,
  );
  throw new Stop(
    `GitHub has commits that aren't here. None of them has run on this computer yet. Look at them now:

${changesBetween(git, base, theirs).join("\n")}
If you know all of it, take it over, and run the same command again:
  git ${isAhead ? "rebase" : "merge --ff-only"} ${theirs}
  pnpm install --frozen-lockfile`,
  );
}

function changesBetween(git, base, commit) {
  const options = ["--numstat", "-z", "--no-renames", "--no-ext-diff", "--no-textconv"];
  const numstat = git.run("diff", ...options, base, commit);
  const lines = [`  ${PAGE}/compare/${base}...${commit}`];
  const count = numstat.split("\0").filter(Boolean).length;
  if (count > MOST_COMPARED) {
    lines.push(`  That page shows ${MOST_COMPARED} files of ${count}. All of them:`);
    lines.push(`  git diff ${base} ${commit}`);
  }
  return [...lines, "", ...describeChanges(numstat), ""];
}

/** Nothing here that GitHub lacks, but for the commit of a run that stopped before it was pushed. */
function onlyOurCommit(git, version) {
  const ahead = git.run("log", "--format=%s", "refs/remotes/origin/main..HEAD");
  if (!ahead) return true;
  const files = git.run("diff", "--name-only", "refs/remotes/origin/main...HEAD").split("\n");
  return ahead === version && files.every((file) => VERSIONED.includes(file));
}

async function versioned(root) {
  const read = async (name) => [name, await readFile(join(root, name), "utf8")];
  return Object.fromEntries(await Promise.all(VERSIONED.map(read)));
}

/** Each tag there, with its own hash. */
function tagsOf(listed) {
  const lines = listed.split("\n").map((line) => line.split("\t"));
  const tags = lines.filter(([, name]) => name && !name.endsWith("^{}"));
  return new Map(tags.map(([hash, name]) => [name.replace("refs/tags/", ""), hash]));
}

/** 1.3.0 of v1.3.0, and nothing of another kind of tag. */
function plain(tag) {
  return /^v(\d+\.\d+\.\d+)$/.exec(tag)?.[1];
}

/** The public half, as "ssh-ed25519 AAAA…". The secret one is git's to read. */
async function tagSigner(setting) {
  if (setting("gpg.format") !== "ssh") return {};
  const configured = setting("--type=path", "user.signingkey") || setting("user.signingkey");
  let text = configured.replace(/^key::/, "");
  if (configured && !/^(key::|ssh-|ecdsa-|sk-)/.test(configured)) {
    const path = configured.replace(/^~(?=[\\/])/, homedir());
    const file = path.endsWith(".pub") ? path : `${path}.pub`;
    text = existsSync(file) ? await readFile(file, "utf8") : "";
  }
  const key = /^((?:ssh|ecdsa|sk)-\S+ [\w+/=]+)/.exec(text.trim())?.[1];
  return { key };
}

async function hasTauri(root) {
  const read = async (path) => JSON.parse(await readFile(join(root, path), "utf8"));
  try {
    const { version } = await read("node_modules/@tauri-apps/cli/package.json");
    return version === (await read("package.json")).devDependencies["@tauri-apps/cli"];
  } catch {
    return false;
  }
}

/** The version in its files if it isn't there yet, the tag of that commit, and both on GitHub in one go. */
async function tagAndPush(run, { files, next, now }) {
  const { git, root, version, tag, done } = run;
  const changed = VERSIONED.filter((name) => files[name] !== next[name]);
  if (changed.length) {
    for (const name of changed) await writeFile(join(root, name), next[name]);
    git.ask("commit", "--quiet", "--message", version, "--", ...changed);
    done(now === version ? `${changed.join(", ")} at ${version}` : `From ${now} to ${version}`);
  }
  need(git.run("status", "--porcelain") === "", "The commit left something behind.", "git status");
  if (!git.attempt("rev-parse", "--verify", "--quiet", `refs/tags/${tag}`).ok) {
    git.ask("tag", "--sign", "--message", `RumTerm Overlay ${version}`, tag, "HEAD");
  }
  // Before anybody sees it: once on GitHub, it stays.
  isSigned(
    run,
    tag,
    `The passphrase may have been mistyped. Take the tag back, then run the same command again:\n  git tag -d ${tag}`,
  );
  run.stands = "Whether the tag reached GitHub isn't sure. Run the same command again to go on.";
  git.ask("push", "--quiet", "--atomic", "origin", "HEAD:refs/heads/main", `refs/tags/${tag}`);
}

/** The commit, if the tag is the maintainer's, and the same here and on GitHub. */
function checkTag(run) {
  const { git, gh, tag, version, done, say } = run;
  bringTag(git, tag);
  isSigned(run, tag);
  const here = git.run("rev-parse", `refs/tags/${tag}`);
  const commit = git.run("rev-parse", `${tag}^{commit}`);
  const { object } = gh.json(`repos/${REPO}/git/ref/tags/${tag}`);
  need(
    object.type === "tag" && object.sha === here,
    `On GitHub ${tag} is another than here. Somebody has moved it.`,
    "Find out who before you do anything else.",
  );
  const there = gh.json(`repos/${REPO}/git/tags/${here}`);
  need(there.object.sha === commit, `On GitHub ${tag} is another commit.`);
  need(
    versionOf(git.run("show", `${commit}:Cargo.toml`)) === version,
    `The program at ${tag} has another version.`,
    "Take the next number.",
  );
  done(`${tag} is signed by you, and is ${commit.slice(0, 7)} here and on GitHub`);
  if (!there.verification?.verified) {
    say(`  --  GitHub doesn't show it as Verified: ${there.verification?.reason ?? "no reason"}`);
  }
  return { commit };
}

/** The one that players' programs will check this release with: its own, or that of the release they have. */
function publicKeyFor(run, commit) {
  const { git, oldKeyOf } = run;
  if (oldKeyOf) {
    bringTag(git, oldKeyOf);
    isSigned(run, oldKeyOf);
  }
  const publicKey = git.run("show", `${oldKeyOf ?? commit}:${KEY}`).trim();
  need(publicKey, `The program has no public key: ${KEY} is empty.`, "Take the next number.");
  return publicKey;
}

/** Fetches a tag that isn't here. One that is here never changes: git refuses. */
function bringTag(git, tag) {
  if (git.attempt("rev-parse", "--verify", "--quiet", `refs/tags/${tag}`).ok) return;
  git.run("fetch", "--quiet", "--no-tags", "origin", `refs/tags/${tag}:refs/tags/${tag}`);
}

function isOwners({ git, signers }, tag) {
  // Without the second, somebody's PGP signature may do, whoever they are. And a tag may be shown under another's name.
  const settings = [`gpg.ssh.allowedSignersFile=${signers}`, "gpg.minTrustLevel=fully"];
  const isSigned = git.attempt(...settings.flatMap((each) => ["-c", each]), "verify-tag", tag).ok;
  return isSigned && git.run("for-each-ref", "--format=%(tag)", `refs/tags/${tag}`) === tag;
}

function isSigned(run, tag, mend = "Take the next number.") {
  need(isOwners(run, tag), `${tag} isn't signed with your key.`, mend);
}

/** Whether the maintainer's key for updates signed that release. Whoever has the GitHub account can publish one for a tag that the
 *  owner made but never released, and so hide what was in it from the next list of changes. */
function isReleasedByOwner({ gh }, { tag_name: tag, assets }, publicKey) {
  if (!assets.some(({ name }) => name === LIST)) return false;
  const what = ["--repo", REPO, "--pattern", LIST, "--output", "-"];
  const list = gh.run("release", "download", tag, ...what);
  try {
    const { signature } = JSON.parse(list).platforms["windows-x86_64"];
    checkSignature(null, signature, publicKey, plain(tag));
    return true;
  } catch {
    return false;
  }
}

/** Against the last release that the maintainer signed. One of somebody else's would hide what came before it. */
function showChanges(run, { releases, remote }, { commit, publicKey }) {
  const { git, say, version } = run;
  const older = releases
    .filter((each) => !each.draft && remote.has(each.tag_name))
    .filter((each) => plain(each.tag_name) && compare(plain(each.tag_name), version) < 0)
    .sort((one, other) => compare(plain(other.tag_name), plain(one.tag_name)));
  let last;
  for (const each of older) {
    const tag = each.tag_name;
    bringTag(git, tag);
    const isSame = git.run("rev-parse", `refs/tags/${tag}`) === remote.get(tag);
    if (isSame && isOwners(run, tag) && isReleasedByOwner(run, each, publicKey)) {
      last = tag;
      break;
    }
    say(`  --  ${tag} is published, but not signed with both your keys`);
  }
  if (!last) {
    say(`\n  No release before it is signed with both your keys, so all of it is new:`);
    say(`  ${PAGE}/tree/${commit}\n`);
    return;
  }
  const base = git.run("rev-parse", `${last}^{commit}`);
  say(`\n  New since ${last}. Read it while GitHub builds:`);
  for (const line of changesBetween(git, base, commit)) say(line);
}

/** The very run of the release workflow that this tag's commit began. */
async function waitForBuild(run, { commit }) {
  const { gh, tag, say, sleep, done } = run;
  const query = `event=push&branch=${tag}&head_sha=${commit}`;
  const address = `repos/${REPO}/actions/workflows/release.yml/runs?${query}`;
  let waited = 0;
  let failures = 0;
  let told = false;
  for (;;) {
    const answer = gh.attempt("api", address);
    failures = answer.ok ? 0 : failures + 1;
    need(failures < 5, "GitHub doesn't answer.", answer.error);
    const runs = answer.ok ? JSON.parse(answer.out).workflow_runs : [];
    const build = runs.find(
      (each) => each.head_sha === commit && each.head_branch === tag && each.event === "push",
    );
    if (build?.status === "completed") {
      need(
        build.conclusion === "success",
        `The build ended with "${build.conclusion}": ${build.html_url}`,
        `If it was a hiccup: gh run rerun ${build.id} --failed --repo ${REPO}\nIf the code is at fault, mend it and take the next number.`,
      );
      done("GitHub built it, and all its checks passed");
      return build;
    }
    if (build && !told) {
      say(`  ..  GitHub is building: ${build.html_url}`);
      told = true;
    }
    need(
      build || !answer.ok || waited < TO_BEGIN,
      "GitHub hasn't begun to build.",
      `${PAGE}/actions`,
    );
    need(waited < TO_END, "The build takes too long.", `${PAGE}/actions`);
    await sleep(BETWEEN_LOOKS);
    waited += BETWEEN_LOOKS;
  }
}

/** The installer, once it is certain that this run built it from this commit. */
async function fetchAndCheck(run, { commit }, build) {
  const { gh, tag, version, installer, done } = run;
  const files = join(run.folder, "files");
  await mkdir(files);
  gh.run("run", "download", `${build.id}`, "--repo", REPO, "--name", "windows", "--dir", files);
  const found = (await readdir(files)).sort().join(", ");
  need(
    found === [SUMS, installer].sort().join(", "),
    `The build should have made ${installer} and ${SUMS}, not: ${found}`,
  );
  const path = join(files, installer);
  const file = await readFile(path);
  need(file.length <= LARGEST, `The installer has ${file.length} bytes: ${LARGEST} at most.`);
  const hash = sha256(file);
  need(
    (await readFile(join(files, SUMS), "utf8")).trim() === `${hash}  ${installer}`,
    `The installer isn't the one in ${SUMS}.`,
  );
  const ref = `refs/tags/${tag}`;
  const vouched = gh.attempt(
    ...["attestation", "verify", path, "--repo", REPO, "--signer-workflow", WORKFLOW],
    ...["--source-digest", commit, "--signer-digest", commit, "--source-ref", ref],
    ...["--deny-self-hosted-runners", "--format", "json"],
  );
  need(
    vouched.ok,
    "GitHub doesn't vouch for this installer: it can't be shown that the release workflow built it from this commit.",
    vouched.error,
  );
  // `--signer-workflow` is only the beginning of a name, in many versions of gh. And another run is another build.
  const holds = JSON.parse(vouched.out).some(({ verificationResult }) => {
    const by = verificationResult?.signature?.certificate ?? {};
    return (
      by.buildSignerURI === `https://github.com/${WORKFLOW}@${ref}` &&
      by.sourceRepositoryDigest === commit &&
      by.sourceRepositoryRef === ref &&
      by.runInvocationURI?.startsWith(`${PAGE}/actions/runs/${build.id}/`)
    );
  });
  need(holds, "Another workflow or another run built this installer.");
  const says = run.versionIn(file);
  need(says === version, `The installer calls itself "${says}", not ${version}.`);
  done(`The installer is what that build made of ${commit.slice(0, 7)}, whole, and ${version}`);
  return { file, hash };
}

async function signIt(run, { publicKey }, file) {
  const { say, sign, key, version, installer, done } = run;
  say(`
  Something in the changes that you don't know? Press Ctrl+C, and no player notices anything.
  If all is as you meant it, type the key's password (nothing shows as you type), then Enter:`);
  const path = join(run.folder, "files", installer);
  let isDone = false;
  for (let tries = 1; !isDone && tries <= 3; tries += 1) {
    if (tries > 1) say("  That didn't work. The password once more, or Ctrl+C:");
    isDone = (await sign({ key, installer: path, version })) && existsSync(`${path}.sig`);
  }
  need(isDone, "It wasn't signed.", "Was the password right, and the key?");
  const signature = (await readFile(`${path}.sig`, "utf8")).trim();
  checkSignature(file, signature, publicKey, version);
  done("Signed, and the players' program will take it");
  return signature;
}

/** Everything goes into a draft, which only the maintainer sees. Published, nothing in it can be changed. */
async function publish(run, { commit, hash, signature }) {
  const { git, gh, tag, version, installer, important, done, sleep } = run;
  const files = join(run.folder, "files");
  const list = listOf({ version, important, installer, signature, tag, repo: REPO });
  await writeFile(join(files, LIST), list);
  const changelog = git.run("show", `${commit}:CHANGELOG.md`);
  const notes = join(run.folder, "notes.md");
  await writeFile(notes, notesOf({ changelog, version, installer, hash, repo: REPO }));

  // Of a run that stopped halfway. Whatever is in them wasn't checked in this one.
  const drafts = () =>
    gh
      .json(`repos/${REPO}/releases?per_page=100`)
      .filter((each) => each.tag_name === tag && each.draft);
  for (const { id } of drafts()) {
    gh.run("api", "--method", "DELETE", `repos/${REPO}/releases/${id}`);
    done("Removed the unfinished draft of an earlier run");
  }
  run.stands = `Nothing is published, but a draft of ${tag} may be there. Run the same command again: it begins a new one.`;
  gh.run(
    ...["release", "create", tag, ...[installer, LIST, SUMS].map((name) => join(files, name))],
    ...["--repo", REPO, "--draft", "--prerelease", "--verify-tag"],
    ...["--title", `RumTerm Overlay ${version}`, "--notes-file", notes],
  );

  const hashes = {
    [installer]: hash,
    [LIST]: sha256(list),
    [SUMS]: sha256(await readFile(join(files, SUMS))),
  };
  const isUploaded = ({ assets }) =>
    assets.length === 3 && assets.every(({ name, digest }) => digest === `sha256:${hashes[name]}`);
  let draft;
  // GitHub may need a moment to list it.
  for (let tries = 0; tries < 10 && !draft; tries += 1) {
    if (tries) await sleep(3 * SECOND);
    const all = drafts();
    need(all.length <= 1, `There are ${all.length} drafts of ${tag}. Another run?`);
    draft = all.find(isUploaded);
  }
  need(draft, "The files in the draft aren't those that were checked.");
  checkTagStays(run);

  run.stands = `Whether ${tag} is published isn't sure. Run the same command again: it says so, or goes on.`;
  const published = JSON.parse(
    gh.run(
      ...["api", "--method", "PATCH", `repos/${REPO}/releases/${draft.id}`],
      ...["-F", "draft=false", "-F", "prerelease=true", "-f", "make_latest=false"],
    ),
  );
  need(!published.draft, "GitHub didn't publish the draft.");
  done("Published under your name, as a pre-release: no player is offered it yet");
  if (!published.immutable) run.say("  --  GitHub doesn't call it immutable. Look at its page");
  whatIsLeft(run, published);
}

function checkTagStays({ git, gh, tag }) {
  const { object } = gh.json(`repos/${REPO}/git/ref/tags/${tag}`);
  const here = git.run("rev-parse", `refs/tags/${tag}`);
  need(object.sha === here, `On GitHub ${tag} was moved just now.`, "Find out by whom.");
}

function isWhole({ version, installer }, { assets, author }) {
  const names = assets.map(({ name }) => name).sort();
  need(
    author?.login === OWNER && names.join() === [installer, LIST, SUMS].sort().join(),
    `${version} is published, but not by this command: ${names.join(", ") || "no files"}, by ${author?.login}.`,
    "Take the next number. If it wasn't you, see your guide, account stolen.",
  );
}

function whatIsLeft({ say, version, tag }, { prerelease }) {
  if (!prerelease) {
    say(`It is for everybody: ${PAGE}/releases/tag/${tag}`);
    return;
  }
  say(`
Left to do:
1. Try it: quit the program, put "tryRelease": "${version}", in its settings.json, start it, and update in Settings, About.
2. For everybody: ${PAGE}/releases/edit/${tag}
   Untick "Set as a pre-release", tick "Set as the latest release", save.`);
}

function sha256(data) {
  return createHash("sha256").update(data).digest("hex");
}
