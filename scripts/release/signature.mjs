// Checks an installer as the players' program will (src-tauri/src/updates.rs), with nothing but the public key.
import { createHash, createPublicKey, verify } from "node:crypto";
import { need } from "./tools.mjs";

/** `signature` and `publicKey` as Tauri's signer writes them: minisign's text, in base64. Without the file, it says only that
 *  the key's owner once signed something as this version. */
export function checkSignature(file, signature, publicKey, version) {
  const text = (encoded) => Buffer.from(encoded.trim(), "base64").toString("utf8").split("\n");
  const key = Buffer.from(text(publicKey)[1] ?? "", "base64");
  const [, first = "", comment = "", second = ""] = text(signature);
  const signed = Buffer.from(first, "base64");
  // Two letters for the kind, eight bytes for which key, and the rest.
  need(key.length === 42 && signed.length === 74, "The signature or the public key can't be read.");
  need(
    signed.subarray(2, 10).equals(key.subarray(2, 10)),
    "That is another key than the one the players' program knows. They couldn't update.",
    "Say with --key where the right one is.",
  );
  need(signed.toString("latin1", 0, 2) === "ED", "The signature is of another kind.");
  const ed25519 = createPublicKey({
    key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]),
    format: "der",
    type: "spki",
  });
  const trusted = comment.replace(/^trusted comment: /, "").replace(/\r$/, "");
  const ofFile = signed.subarray(10);
  const both = Buffer.concat([ofFile, Buffer.from(trusted)]);
  const isOfFile = () =>
    verify(null, createHash("blake2b512").update(file).digest(), ed25519, ofFile);
  const holds =
    verify(null, both, ed25519, Buffer.from(second, "base64")) && (file === null || isOfFile());
  need(holds, "The signature isn't right.");
  need(trusted.split("\t").includes(`version:${version}`), `It isn't signed as ${version}.`);
}

/** The version that Windows shows for an installer, or "". */
export function versionIn(file) {
  const name = Buffer.from("FileVersion\0", "utf16le");
  let at = file.indexOf(name);
  if (at === -1) return "";
  at += name.length;
  let version = "";
  // Filled up with nothing before it, and ended by nothing.
  for (; at + 1 < file.length && version.length < 40; at += 2) {
    const letter = file.readUInt16LE(at);
    if (letter !== 0) version += String.fromCharCode(letter);
    else if (version) break;
  }
  return version;
}
