// Runs git and gh for `pnpm release`, without a shell, so that no name can be taken for a command.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { delimiter, isAbsolute, join, relative } from "node:path";

/** What must not go on, and how to mend it. */
export class Stop extends Error {
  constructor(what, mend = "") {
    super(printable([what, mend].filter(Boolean).join("\n")));
  }
}

export function need(holds, what, mend) {
  if (!holds) throw new Stop(what, mend);
}

/** A key or a password that somebody put into the environment is for no program we start. */
export function withoutSecrets(env) {
  const kept = Object.entries(env).filter(([name]) => !/^(TAURI|GH|GITHUB)_/i.test(name));
  return Object.fromEntries(kept);
}

/** Names and answers from elsewhere may hold what moves the cursor, hides a line or turns the writing round. */
export function printable(text) {
  return text.replace(/\r\n/g, "\n").replace(/(?!\n)[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, "?");
}

/** Where a program is. Windows would look in the current folder first, and pnpm puts one of ours before all others: what
 *  lies in the repository is never taken for git or gh. */
export function programAt(name, env, root) {
  if (isAbsolute(name)) return name;
  const path = Object.entries(env).find(([key]) => key.toUpperCase() === "PATH")?.[1] ?? "";
  const file = process.platform === "win32" ? `${name}.exe` : name;
  const isOutside = (folder) => {
    const way = relative(root, folder);
    return way.startsWith("..") || isAbsolute(way);
  };
  const folders = path.split(delimiter).map((folder) => folder.replace(/^"|"$/g, ""));
  const found = folders
    .filter((folder) => isAbsolute(folder) && isOutside(folder))
    .map((folder) => join(folder, file))
    .find((each) => existsSync(each));
  need(found, `${name} isn't installed, or this window was opened before it was.`);
  return found;
}

function call([program, ...before], args, { cwd, env, asks = false }) {
  const { status, stdout, stderr, error } = spawnSync(
    programAt(program, env, cwd),
    [...before, ...args],
    {
      cwd,
      env,
      encoding: "utf8",
      maxBuffer: 256 * 1024 * 1024,
      stdio: asks ? ["inherit", "ignore", "inherit"] : ["ignore", "pipe", "pipe"],
    },
  );
  if (error) throw new Stop(`${program} couldn't be started: ${error.message}`);
  return { ok: status === 0, out: (stdout ?? "").trimEnd(), error: (stderr ?? "").trim() };
}

/** `run` stops at a failure, `attempt` says of it, and `ask` lets it talk with whoever is at the keyboard. */
function tool(name, command, cwd, env) {
  const attempt = (...args) => call(command, args, { cwd, env });
  const check = ({ ok, out, error }, args) => {
    need(ok, `This failed: ${name} ${args.slice(0, 2).join(" ")}`, error);
    return out;
  };
  return {
    attempt,
    run: (...args) => check(attempt(...args), args),
    ask: (...args) => check(call(command, args, { cwd, env, asks: true }), args),
  };
}

export function tools({ root, gh, env }) {
  // gh's own sign-in may be a token there; what would point it elsewhere goes.
  const forGh = { ...env, GH_PROMPT_DISABLED: "1", GH_NO_UPDATE_NOTIFIER: "1", NO_COLOR: "1" };
  for (const name of Object.keys(forGh)) {
    if (/^(TAURI_|GH_(REPO|HOST|DEBUG|FORCE_TTY)$)/i.test(name)) delete forGh[name];
  }
  const github = tool("gh", gh, root, forGh);
  return {
    git: tool("git", ["git"], root, withoutSecrets(env)),
    gh: { ...github, json: (...args) => JSON.parse(github.run("api", ...args)) },
  };
}

/** 1.10.0 is after 1.9.0. */
export function compare(one, other) {
  const [a, b] = [one, other].map((version) => version.split(".").map(Number));
  return a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
}
