// `pnpm fix`: writes the bindings, fixes what ESLint can, and formats everything.
import { fail, run } from "./lib.mjs";

for (const command of [
  "cargo fmt --all",
  "node scripts/bindings.mjs",
  "eslint . --fix",
  "prettier --write --log-level warn .",
]) {
  const { code, output } = await run(command);
  if (code !== 0) fail(`$ ${command}\n${output.trim()}\n`);
}
