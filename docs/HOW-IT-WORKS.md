# How it works

This page gives an overview of RumTerm Overlay. If you want to know whether the program is safe, read
[SECURITY.md](../SECURITY.md) too.

## The parts

```mermaid
flowchart LR
    game["The game's window"]
    site["RumTerm: API, icons, screens"]
    github["GitHub: new versions"]
    subgraph program["RumTerm Overlay"]
        shell["Shell: windows, keys, tray<br/>(src-tauri/)"]
        ui["Pages: overlay, search window, Settings<br/>(ui/)"]
        core["Core: rules, state, network, sign-in<br/>(crates/core/)"]
    end
    game -- "where it is" --> shell
    shell -- "what happened" --> core
    core -- "what to show" --> shell
    shell <-- "views and commands" --> ui
    core <--> site
    core <--> github
```

- **The core** has all rules, all state and the network. It cannot reach a window, and it has no code for Windows.
- **The shell** makes the windows, the hotkeys and the tray icon. All the program's own calls to Windows are here.
- **The pages** draw the views that they get, and send commands back. They have no sign-in. The program refuses their
  requests to every server but the one with the icons.
- **The screens** are the content of the overlay and of the search window. The site makes them. The program gets them while
  it runs, so the site can correct them without a new version of the program.

There are three windows: the overlay, the search window and Settings. None of them opens a page from the internet. You sign in
with your own browser.

## What goes where

**The game comes to the front.** The shell asks Windows at short intervals for the window of the game. It puts the overlay
above that window, and takes the hotkeys. When you go to another program, it hides the overlay and gives the hotkeys back.

**An item sells:**

1. The site tells the core about a sale.
2. If the sale is yours, the core adds a notification to the view of the overlay.
3. The shell gives the new view to the page, and the screen shows it.

**You press F7:**

1. Windows tells the shell. The shell shows the search window and gives it the keyboard.
2. The screen looks for items in its own copy of the item list. For other searches, it names one of the queries that the
   program has. The core sends that query to the site and gives the answer back.
3. You open a result. The screen says which one, the program makes the address, and your browser opens the page.
4. You press Esc or F7. The shell closes the search window and gives the keyboard back to the game.

**You sign in:**

1. The core makes a secret, and a number that it calculates from the secret. Nobody can calculate the secret from that number.
2. The core starts to listen on your PC, where only programs on the same PC can connect. The shell opens a page of the site in
   your browser. The address of the page contains the number, but not the secret.
3. You click "Approve". The page sends a code to the program, through your browser.
4. The core sends the code and the secret to the site, and gets the sign-in. The code has no value without the secret.
5. The core stops listening when it gets the code. It also stops if you click "Cancel", or after 15 minutes.

## Why the program does not trust the screens

Nobody signs the screens. The program checks that they arrived complete, but that does not show who made them. For this
reason, no protection depends on good screens. The protection is what a window can do at all:

- Each window has its own short list of commands. The program refuses all others.
- A page names what it wants, and the program makes each address, query and path itself.
- The program locks each window from the outside. A page cannot leave its window, download files or open other windows.

If new screens do not work, the program goes back to the last ones that worked.
[SECURITY.md](../SECURITY.md#what-the-screens-from-the-site-can-do) says what is left.

## Where to look in the code

| Question                                         | Start here                                                                                                            |
| ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| Which checks keep the promises in SECURITY.md?   | [`check-forbidden.mjs`](../scripts/check-forbidden.mjs), [`check-locks.mjs`](../scripts/check-locks.mjs)              |
| What does the program ask of Windows?            | [`src-tauri/src/platform/windows.rs`](../src-tauri/src/platform/windows.rs)                                           |
| What does the program do first?                  | [`src-tauri/src/main.rs`](../src-tauri/src/main.rs)                                                                   |
| How does it follow the game?                     | [`src-tauri/src/game.rs`](../src-tauri/src/game.rs)                                                                   |
| What can a page make the program do?             | [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs), [`src-tauri/capabilities/`](../src-tauri/capabilities)   |
| How does it get and keep the screens?            | [`crates/core/src/screens/`](../crates/core/src/screens), [`src-tauri/src/screens.rs`](../src-tauri/src/screens.rs)   |
| What do the screens get from the program?        | [`contract/interface/`](../contract/interface)                                                                        |
| What does it send to the site?                   | [`contract/`](../contract), [`crates/core/src/live/`](../crates/core/src/live)                                        |
| How does the sign-in work, and where is it kept? | [`crates/core/src/auth/`](../crates/core/src/auth), [`src-tauri/src/credentials.rs`](../src-tauri/src/credentials.rs) |
| How does it update itself?                       | [`crates/core/src/updates/`](../crates/core/src/updates), [`src-tauri/src/updates.rs`](../src-tauri/src/updates.rs)   |
| What decides what you see?                       | [`crates/core/src/state/`](../crates/core/src/state), [`crates/core/src/view/`](../crates/core/src/view)              |
