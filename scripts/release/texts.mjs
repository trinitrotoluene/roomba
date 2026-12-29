// What a release says of itself, and the version in the files that name it.
import { need } from "./tools.mjs";

export const VERSIONED = ["Cargo.toml", "Cargo.lock", "CHANGELOG.md"];
const OURS = ["rumterm-core", "rumterm-overlay"];
const OWN = /(\n\[workspace\.package\]\nversion = ")([^"]+)"/;

export function versionOf(cargoToml) {
  return OWN.exec(`\n${cargoToml}`)?.[2] ?? "";
}

/** The same in every place: whatever the files say now, by name. `## Next` in the changelog becomes this version. */
export function atVersion(files, version) {
  const news = files["CHANGELOG.md"];
  let lock = files["Cargo.lock"];
  for (const name of OURS) {
    lock = lock.replace(
      new RegExp(`(\\nname = "${name}"\\nversion = ")[^"]+"`),
      (_, before) => `${before}${version}"`,
    );
  }
  return {
    "Cargo.toml": `\n${files["Cargo.toml"]}`
      .replace(OWN, (_, before) => `${before}${version}"`)
      .slice(1),
    "Cargo.lock": lock,
    "CHANGELOG.md": newsOf(news, version).length
      ? news
      : news.replace(/^## Next[ \t]*$/m, `## ${version}`),
  };
}

/** Each new thing on a line of its own. As the program reads it (crates/core/src/updates/news.rs). */
export function newsOf(changelog, version) {
  const news = [];
  let ours = false;
  for (const line of changelog.split(/\r?\n/).map((each) => each.trim())) {
    if (line.startsWith("## ")) ours = line === `## ${version}`;
    else if (ours && line.startsWith("- ")) news.push(line);
    else if (ours && line && news.length) news.push(`${news.pop()} ${line}`);
  }
  return news;
}

export function notesOf({ changelog, version, installer, hash, repo }) {
  const news = newsOf(changelog, version);
  need(news.length, `CHANGELOG.md has nothing about ${version}.`);
  return `${news.join("\n")}

## Installing

Download \`${installer}\` below and run it. It needs no administrator rights. On a first install, choose "I Agree" to accept the terms.

Windows will probably say "Windows protected your PC", because this program has no paid Windows certificate. Download it only from this page. If you want to go on, choose "More info", then "Run anyway". If Smart App Control is on, Windows blocks the program. Do not turn it off for this program.

The program is free and comes without a warranty. You use it at your own risk: [the terms](https://github.com/${repo}/blob/v${version}/TERMS.txt).

[What it can and cannot do on your PC](https://github.com/${repo}#what-it-can-and-cannot-do), and what it sends where.

To check the file first, compare its SHA-256 with what \`Get-FileHash .\\${installer}\` says in PowerShell:

\`\`\`text
${hash}
\`\`\`

That shows the download is whole. [How to tell that it is genuine](https://github.com/${repo}#verify-a-download) goes further.

If you have the program already, update in Settings, under About: it takes only what is signed with the maintainer's key.
`;
}

/** What the program looks for (crates/core/src/updates/fetch.rs). */
export function listOf({ version, important, installer, signature, tag, repo }) {
  const url = `https://github.com/${repo}/releases/download/${tag}/${installer}`;
  const list = {
    version,
    pub_date: new Date().toISOString(),
    important,
    platforms: { "windows-x86_64": { url, signature } },
  };
  return `${JSON.stringify(list, null, 2)}\n`;
}
