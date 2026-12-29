# RumTerm Overlay

A Tauri 2 overlay for a game, on Windows. `docs/HOW-IT-WORKS.md` gives the overview. The code and its comments are the
authority.

## Commands

- `pnpm check:fast`: types and lint in seconds, while you write.
- `pnpm fix`, then `pnpm check`: before every commit. Run one cargo build at a time.
- `pnpm bindings`: after a change to a type in `crates/core/src/view`.
- `pnpm contract`: after a change to `contract/documents`, `contract/reads`, the themes or `CONTRACT`.
- `pnpm check:documents`: compares the GraphQL documents with the list of the site. Run it by hand.
- `pnpm check:deps`: advisories, licences and sources. It needs `cargo-deny`.
- `pnpm dev:ui`: every state of the program's own pages, at <http://localhost:1420/gallery.html>.
- `pnpm shots [text]`: pictures of those states, in `shots/`. `pnpm shots:app`: a picture of the whole program, on Linux.
  Look at them after a change that shows.
- `pnpm fake-api`: an invented API on this computer. The first comment in `scripts/fake-api.mjs` says how to use it.
- `pnpm build:windows`: the installer. `pnpm build:lock-test`: the program that attacks the program's own windows.

## Never

- Send input, hook, open another process, read its memory or capture the screen. The player can get a ban.
- Call `set_focus()` of Tauri, which can press a key. Use `platform::focus`. Change the overlay only through
  `platform::apply_overlay`.
- Take the focus from the game, unless the player pressed the search key or clicked a window of the program.
- Log these, or send them to a webview: tokens, callback URLs, request or response bodies.
- Edit generated files by hand: `ui/src/bindings`, `contract/interface/contract.json`.
- Change a text in `contract/documents` or `contract/reads`. They are the texts of the site, byte for byte.
- Match or key anything by a name. Use the id from the game, as a `String`: JavaScript cannot hold 64 bits.
- Call the live API from a test or a script. Put data of a real player in a test or a picture.
- Start a program, load a library, or make a window without `app_windows::builder`. The site is hostile: see `SECURITY.md`.
- Put a new number in `scripts/check-locks.mjs` before you read that lock again. Then run the lock test on Windows.
- Change the identifier `app.rumbagh.overlay`. Settings and stored sign-ins would be lost.
- Commit a private key, also not one for a test.

## Where things go

- `crates/core`: every rule and all state, without Tauri or Windows. Rules are plain functions of (state, input, now).
- `src-tauri`: windows, tray, hotkeys, commands. Win32 and `unsafe` are only in `platform/windows.rs`, with a twin in
  `platform/stub.rs`. Do not create a window inside an event handler: that deadlocks on Windows. Spawn it.
- `ui`: draws the view that it gets. Only `ipc.ts` imports `@tauri-apps/api`. Windows do not import each other: shared parts
  go in `shared/`. Join class names from CSS modules with `cx`. Do not write an inline `<style>`: the CSP refuses it.
- `ui/src/overlay` and `ui/src/lookup` load their screen and give it its host (`contract/interface`). The screens come from
  the site while the program runs. Never commit them.
- **A new command** goes in six places: `commands.rs`, `COMMANDS` in `build.rs`, `generate_handler!` in `main.rs`, the
  capability file of each window that can call it, `MAY_CALL` in `check-locks.mjs`, and `ipc.ts`.
- **A new version of a library** goes in the root `Cargo.toml`. If `check-locks.mjs` names the library, read its source again
  first.
- **What players get** goes in `CHANGELOG.md` under `## Next`, one `- ` line for each thing. Do not change the version
  number.

## What players read

- The site is "RumTerm". Coins end in `hc`. An item shows its icon, tier and name.
- Do not explain a control with text. Do not use middle dots.
- Every command that fails shows its reason. Old or missing data says so.
- The public documents are in Simplified Technical English (ASD-STE100).
