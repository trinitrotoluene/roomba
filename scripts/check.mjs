// `pnpm check`: everything a commit needs. `pnpm check:fast`: types and lint, for the inner loop.
// Runs every step even after a failure, and prints the output of those that fail.
import { run } from "./lib.mjs";

const fast = process.argv.includes("--fast");
const clippy = "cargo clippy --workspace --all-targets --locked";

const lockTest =
  "cargo clippy -p rumterm-overlay --features lock-test --locked --target " +
  `x86_64-pc-windows-${process.platform === "win32" ? "msvc" : "gnu"}`;

const types = ["types", "tsc -p ui/tsconfig.json"];
const lint = ["eslint", "eslint . --max-warnings 0"];

// The steps of a lane run one after another, the lanes at the same time. Cargo allows one build at once.
const lanes = fast
  ? [[types], [lint], [["core", "cargo check -p rumterm-core --locked"]]]
  : [
      [types, ["prettier", "prettier --check --log-level warn ."]],
      [lint, ["ui tests", 'node --experimental-strip-types --test "ui/src/**/*.test.ts"']],
      [
        ["forbidden calls", "node scripts/check-forbidden.mjs"],
        ["locks", "node scripts/check-locks.mjs"],
        ["contract", "node scripts/contract.mjs --check"],
        ["release tests", 'node --test "scripts/**/*.test.mjs"'],
      ],
      [
        ["rustfmt", "cargo fmt --all --check"],
        ["clippy", `${clippy} -- -D warnings`],
        // platform/windows.rs is compiled by nothing else on Linux. On Windows the step above has it.
        ...(process.platform === "win32"
          ? []
          : [["clippy (Windows)", `${clippy} --target x86_64-pc-windows-gnu -- -D warnings`]]),
        ["clippy (lock test)", `${lockTest} -- -D warnings`],
        // Also runs the Rust tests, which is how ts-rs writes the types.
        ["rust tests and bindings", "node scripts/bindings.mjs --check"],
      ],
    ];

const started = performance.now();
let failed = 0;

async function step([name, command]) {
  const { code, output, seconds } = await run(command, { env: { CARGO_TERM_COLOR: "never" } });
  console.log(`${code === 0 ? "ok    " : "FAILED"} ${seconds.toFixed(1).padStart(5)} s  ${name}`);
  if (code !== 0) {
    failed += 1;
    console.log(`\n$ ${command}\n${output.trim()}\n`);
  }
}

await Promise.all(
  lanes.map(async (lane) => {
    for (const each of lane) await step(each);
  }),
);

const total = ((performance.now() - started) / 1000).toFixed(1);
console.log(
  failed ? `${failed} failed, ${total} s. "pnpm fix" fixes what it can.` : `All ok, ${total} s.`,
);
process.exitCode = failed ? 1 : 0;
