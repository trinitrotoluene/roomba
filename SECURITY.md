# Security

## How to report a problem

Use **Report a vulnerability** under the Security tab of this repository. Only the maintainer sees your report. Do not write
in the Discord channel about something that puts players at risk. Only the newest version gets corrections.

## What the program touches

- **The game.** The program asks Windows for the title, class, style and position of the game's window. It also asks which
  window is in front. It gives that window the keyboard back after you use the search window, the overlay or Settings. It
  does nothing else to the game. It does not open its process, read its memory or files, or put code into it. It does not
  send input to it or capture the screen.
- **Other windows.** The program asks Windows which windows are above the game, and where the mouse is. It never reads the
  contents of a window. If you keep a log, the log never contains the title of another program's window.
- **Your PC.** The program keeps its settings, the item list, the screens and the files of WebView2. If you turn on the log,
  it keeps at most 5 MB of that. "Start with Windows" adds an entry to your own list of startup programs.
- **Your sign-in.** One token is in Windows Credential Manager. No page gets it, and the log never contains it. If you
  uninstall the program, the token stays: sign out first.
- **Your browser, while you sign in.** You approve the sign-in on a page of RumTerm in your own browser. The program never sees your
  password or that page. It waits for the answer on `127.0.0.1`, which other computers cannot reach, for 15 minutes at most.
  It accepts only a code that comes from a page of the site for this sign-in. The code has no value without a secret that
  stays in the program.
- **Your RumTerm account.** The program reads your data, and signs in and out. It can start or end a gathering session only while you use
  the overlay with F8. While you use the search window, it can make a craft plan. It can change and delete the craft plans that it
  made, and no others. But the token is an ordinary sign-in: a person who steals it can act as you on the site.

## What leaves your PC

| Where to          | What for                                                                                                                                                                                                                                                |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `api.rumbagh.app` | Your sign-in, your data, the text that you type in the search window, and the items and amounts of the craft plans that you make or change there. It also learns the version of the program, and for which of your characters the overlay plays a sound |
| `cdn.rumbagh.app` | The icons                                                                                                                                                                                                                                               |
| `rumbagh.app`     | The screens. The request contains nothing about you, but the site sees your internet address. When you click "Sign in", your browser opens a page there                                                                                                 |
| `github.com`      | New versions, and the installer after your click. GitHub does not learn which version you have                                                                                                                                                          |
| Microsoft         | The installer gets WebView2 if your PC does not have it. WebView2 can send its own diagnostic data                                                                                                                                                      |

The program has no telemetry of its own.

## What the screens from the site can do

The site supplies the screens of the overlay and of the search window. This lets the site correct them without a new version
of the program. Nobody signs them. For this reason, the program gives them few rights, and does not trust them.

Whatever a screen contains, it **cannot**

- open or change your files, start a program or install something
- get your sign-in from the program, control Settings or the updates, or read the log
- leave its window, download a file, or make you choose a file
- stay after the program gets good screens that work. The program looks for new ones when it starts, and every few hours.

**It is still a web page.** If someone takes over the site, a changed screen can

- show you something false
- read and send out your data on RumTerm, for example your orders, and what you type in the two windows
- do what you can do there: start or end a gathering session, pin a plan, move the overlay, or open Settings or a page of the
  site
- make craft plans while the search window is open, and change or delete the craft plans that the program made, with what
  you added to them on the site. The program makes at most 10 such changes in a minute
- make the program slow or stop it.

This is almost the same risk as when you use the site in your browser. The site gets your sign-in there too, with each request.

One rule is sufficient: **the overlay and the search window never ask for a password or a download.** If they do, do not do it.
You sign in with your own browser, and get updates in Settings. You can open Settings from the tray icon.

**Approve a sign-in only if you clicked "Sign in" in the program immediately before.** If someone sent you a link to that page, close
it.

### Known limits

- The program refuses requests from the screens to other servers. It cannot refuse the look-up of a server's name, or a
  connection made in advance (`preconnect`). Text can go out in such names. Such a connection
  can also reach each port on your PC where a program listens, not only the port of a sign-in. It carries no request, but with
  `https` it carries a server name that the screen chooses. It cannot sign anybody in. The lock test does not try this.
- If new screens do not work, the program goes back to the last ones that worked. Those can be the changed ones.
- The screens can leave some text in the storage of their pages, or in the log.
- Another program on your PC can see the code of a sign-in, or take the place of the program that waits. It does not get the
  secret, so it cannot use the code. But it can read the token in Windows Credential Manager, as each program that you start can.
- A sign-in that nobody uses can stay on the site. This can occur if the program stops at the moment when it gets the sign-in, or
  if the site completes it after the program stopped waiting for the answer. You see it in the list of your account on the site,
  and you can sign it out there.
- The library for the web pages (`wry`) turns off Microsoft's SmartScreen in the windows of the program. Those windows refuse
  all downloads.
- The installer is made with NSIS, which has its own protection against false libraries. The checks here do not include it.
- A fault in Microsoft's WebView2 can break these protections, as it can in a browser.

## Updates

- The program downloads and installs no new version without your click. No setting changes that.
- The program accepts only an installer that the maintainer's key signed for that version. It never installs an older
  version.
- The list of versions must name an installer in this repository. GitHub then sends the download on to another server. For
  this reason, the signature protects you, not the address.
- GitHub builds the installer. The maintainer checks the build and signs it on their own computer. The maintainer promises
  that the key is on no server: no code can prove that.
- The public half of the key is in `src-tauri/update-key.pub`. If that file is empty, the build does not look for updates.

A person who takes over GitHub can hide a new version or give it a false reason. That person can also offer you any newer
version that the maintainer signed. New players can then get a false installer there. If someone steals the key, these
protections do not help.

## What a scan of the program finds

The program has no Windows certificate, so Windows gives a warning. A scan also finds these calls. They come from libraries,
and the program's own code uses none of them:

- **`SendInput`**: the window library (`tao`) can press a key to bring a window to the front. The menu library (`muda`) uses
  it for its ready-made Copy and Paste items. The program does not use these functions, and its checks refuse them.
- **`GetAsyncKeyState`, `GetKeyState` and `GetKeyboardState`**: `tao` asks for the state of the keys when you use a window
  of the program, and when that window gets or loses the keyboard. The hotkey library (`global-hotkey`) asks whether a hotkey of
  the program is still down.
- **`RegisterRawInputDevices` and `GetRawInputData`**: `tao` registers for raw input from the mouse and the keyboard when the
  program starts. It gets that input only while a window of the program is in front, not while you play. The program does not use it.

The program takes F7, F8 and F9, or the keys that you chose. It does this only while the game, or a window of the program
above the game, is in front. While you use the overlay with F8, it also takes the arrows, Enter and Esc.

## How to check this in the code

1. **Does it touch the game?** Only as above. All its own calls to Windows are in `src-tauri/src/platform/windows.rs`
   (`find_game`, `focus_window`). `scripts/check-forbidden.mjs`, `clippy.toml` and `deny.toml` refuse known dangerous calls
   and libraries. They prevent errors, but they are not a proof.
2. **Does it watch my keys?** No. It registers hotkeys with Windows: `src-tauri/src/hotkeys.rs` and `move_keys.rs`.
3. **What does it send?** The queries are in `contract/documents/` and `contract/reads/`, the live messages in
   `crates/core/src/live/`. The addresses are in `crates/core/src/api/endpoints.rs`, `crates/core/src/screens/fetch.rs` and
   `crates/core/src/links.rs`. Test: `the_request_tells_nothing_of_the_player_and_a_known_pack_is_not_fetched_again`.
4. **Where is my sign-in?** In Windows Credential Manager: `src-tauri/src/credentials.rs`. Tests:
   `the_code_and_the_secret_of_the_challenge_give_the_session`, `a_cancel_during_the_exchange_leaves_no_session`. What can
   answer the program while it waits: `crates/core/src/auth/request.rs`. Tests:
   `a_hostile_form_is_refused_for_what_is_wrong_with_it`, `a_foreign_request_doesnt_end_the_wait_and_the_code_closes_the_port`.
5. **What can the screens call?** The commands in `src-tauri/capabilities/overlay.json` and `lookup.json`. Tests:
   `a_window_can_call_its_own_commands_alone_and_a_page_from_outside_none`,
   `what_the_program_does_not_have_or_is_too_large_is_never_sent`,
   `a_plan_that_was_not_made_here_by_this_account_is_never_changed_or_deleted`.
6. **Can the screens leave their window?** No: `lock_page` in `platform/windows.rs`, `may_reach` in
   `src-tauri/src/app_windows.rs`, and the policy in `src-tauri/tauri.conf.json`. Test:
   `our_pages_reach_only_us_and_the_icons`, `our_windows_show_only_our_pages`.
7. **Can a link start a program?** No: `page_to_open` in `crates/core/src/links.rs`. Test:
   `only_a_page_of_the_site_a_commit_or_the_release_may_be_opened`.
8. **Can an update come from someone else?** Not without the key: `update_of` in `src-tauri/src/updates.rs`. Tests:
   `only_what_the_owner_signed_as_that_very_version_is_taken`, `an_older_version_or_the_same_is_none`,
   `nothing_is_brought_or_installed_without_a_click_however_long_the_game_is_closed`,
   `no_window_can_call_the_librarys_own_commands`.
9. **Is the installer made from this code?** [Verify a download](README.md#verify-a-download) shows it:
   `.github/workflows/release.yml`.
10. **Can a false library beside the program load?** Not in a release: `only_system_libraries` in `src-tauri/build.rs`. A
    build made on Linux does not have all of this protection.
11. **What if someone removes a protection?** `scripts/check-locks.mjs` or `scripts/check-release.mjs` then fails, and
    GitHub does not attest the installer.

Only Windows can show that the locks on the windows work. The lock test (`src-tauri/src/lock_test.rs`) attacks the real
windows with hostile screens, which also try to reach the port of a sign-in. It attacks a window of its own with a hostile page.
Run `pnpm build:lock-test`, then open the program in
`dist-windows/lock-test/`. The maintainer starts this test by hand: a release does not need it to pass.
