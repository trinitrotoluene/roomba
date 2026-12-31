# RumTerm Overlay

RumTerm Overlay is a small Windows program for players of BitCraft Online. It shows information from the website
[RumTerm](https://rumbagh.app) above the game, so you do not have to change to a browser.

**The site supplies what you see above the game.** The overlay and the search window show screens that the program gets from
RumTerm while it runs. That code is not in this repository, so the program
[limits what the screens can do](#what-it-can-and-cannot-do).

This program is not affiliated with or endorsed by Clockwork Labs. The names and images of the game belong to their owners.

## Install

You need a 64-bit Windows 10 or 11 PC with an Intel or AMD processor. You do not need administrator rights. Download the
installer (`…-setup.exe`) only from the [newest release](https://github.com/trinitrotoluene/roomba/releases/latest), then
open it. On a first install, it shows the [terms](TERMS.txt). Choose **I Agree** to continue.

If there is no release yet, you can [build it yourself](#build-it-yourself).

The program is free and comes without a warranty. You use it [at your own risk](#copyright).

Versions below 1.0 are a beta. If something does not work, [report it](#if-something-does-not-work).

Windows will probably give you a warning:

- **Your browser says that the file is not commonly downloaded.** To continue, choose to keep the file.
- **"Windows protected your PC".** The program has no paid Windows certificate. [Check the file](#verify-a-download) first.
  Then choose **More info** and **Run anyway**.
- **Smart App Control blocks the program.** Some Windows 11 PCs have this protection, and it gives no way to continue. Do not
  turn it off for this program.

You get later versions in the program, in **Settings**, **About**.

To remove the program, sign out in **Settings**, **Account**. Then uninstall it, with "Delete the application data" ticked.
If you do not sign out first, your sign-in stays in Windows Credential Manager.

## What it does

- **Notifications**, with a sound if you want one: orders, stamina, hunger, passive crafts, crops, your pinned craft plan and
  your alerts on the site.
- **Gathering sessions**: the time, the worth, the items and your XP. You can start and end a session in the overlay.
- **Your characters**: their stamina, their passive crafts, and what they planted or placed.
- **A pinned craft plan**: what you must still gather and make. You can make a small plan in the search window.
- **Search**: items, stores, players, claims, your craft plans, your crafts and your orders.

Your mouse clicks go through the overlay to the game. Press **F7** to open the search window. Press **F8** to use the mouse
on the overlay, for example to move it. Press F8 again to go back to the game. Press **F9** to hide the overlay or to show it
again.

You need a RumTerm account. Open **Settings** from the menu of the tray icon, then click **Sign in** under **Account**. Your
browser opens a page of RumTerm: click **Approve** there. After the first sign-in, **Settings** shows the page **Keys**, where you can choose other keys. The overlay and its keys work only while the
game is in front.

## What it can and cannot do

- **The game**: the program asks Windows about the window of the game, and gives that window the keyboard back. It does
  nothing else to the game. It does not read its memory or files, put code into it, send input to it or capture the screen.
- **Your PC**: it keeps its settings, copies of the item list and of the screens, and the files of WebView2. Your sign-in is
  in Windows Credential Manager. It writes a log only if you turn that on, and it sends the log to nobody.
- **The network**: it connects to RumTerm, and to GitHub for new versions. While you sign in, it also waits for an answer from
  your browser, on your PC only. RumTerm gets the text that you
  type in the search window, and the items and amounts of the craft plans that you make there. The program has no telemetry of its own. Microsoft's WebView2 can send diagnostic data to Microsoft.
- **Your RumTerm account**: it reads your data. It can start or end a gathering session only while you use the overlay with F8. It
  can make craft plans, and change or delete the craft plans that it made.
- **Updates**: the program installs an update only after your click, and only if the maintainer signed it.

**The screens from the site** are web pages with few rights. They cannot open your files, start programs or get your sign-in
from the program. In the overlay and the search window, they can show anything. They can also send out what you type there, and
your data on RumTerm. Those two windows never ask for a password or a download. If they do, do not do it.

[SECURITY.md](SECURITY.md) has the details, the known limits, and the places in the code where you can check each statement.

## If something does not work

If you do not see the overlay above the game, set the game to Borderless. For other problems, write in
[the RumTerm channel on Discord](https://discord.com/channels/558439686083969035/1470463440752476406). It is on the official
BitCraft server. Join that server first, or the link shows nothing. Write what happened, what you expected, and the lines
"Version", "Screens" and "Game" from **Settings**, **About**.

A log helps. Turn on "Keep a log" in **Settings**, **About**, and make the problem occur again. Then add the files from
the log folder. They do not contain your sign-in, but they can contain the ids of your characters. Everybody in the channel
can read them.

If the program stops immediately, press Win+R and enter `"%LOCALAPPDATA%\RumTerm Overlay\rumterm-overlay.exe" --log`. The log
is then in `%LOCALAPPDATA%\app.rumbagh.overlay\logs`.

Do not write about a security problem in the channel. [Report it privately](SECURITY.md#how-to-report-a-problem).

## Verify a download

- **The release page**: the page is in this repository, **trinitrotoluene** released it, and it has the mark **Immutable**.
  Nobody can change the files of such a release. In the list of tags, its tag has the mark **Verified**.
- **The file is complete**: open PowerShell in the folder of the download (`cd ~\Downloads`). Run
  `Get-FileHash .\rumterm-overlay_<version>_x64-setup.exe`. It must show the same SHA-256 as the release page. Capital
  letters make no difference.
- **GitHub built the file from this code**: you need the [GitHub CLI](https://cli.github.com) and a GitHub account. Run
  `gh auth login` one time. Then run this in the folder of the download:

  ```bat
  gh attestation verify rumterm-overlay_<version>_x64-setup.exe --repo trinitrotoluene/roomba --signer-workflow trinitrotoluene/roomba/.github/workflows/release.yml --format json --jq ".[].verificationResult.signature.certificate.sourceRepositoryDigest"
  ```

  It shows the commit that the file comes from, or an error. After the installation, **Settings**, **About** shows the first
  seven characters of the same commit.

If a check fails, do not open the file.

## Build it yourself

You need the same type of PC as for the installer.

1. Install these programs:
   - [Git](https://git-scm.com/downloads/win).
   - [Build Tools for Visual Studio](https://visualstudio.microsoft.com/downloads/), under "Tools for Visual Studio". Tick
     **Desktop development with C++**. The download is several GB.
   - [Rust](https://rustup.rs), with the default choices.
   - [Node.js](https://nodejs.org) 24 LTS. Version 22.13 or later also works.
   - [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), the "Evergreen" runtime. Windows 11 has it.
2. Open a new **Command Prompt**, because PowerShell can refuse to run `npm` and `pnpm`. Run these commands:

   ```bat
   npm install -g pnpm@10
   git clone https://github.com/trinitrotoluene/roomba.git
   cd roomba
   rustup toolchain install
   pnpm install --frozen-lockfile
   pnpm build:windows
   ```

3. Find the installer and its checksum in `dist-windows\`.

| If you see this                      | Do this                                                                               |
| ------------------------------------ | ------------------------------------------------------------------------------------- |
| "is not recognized as … a command"   | Open a new Command Prompt                                                             |
| "linker `link.exe` not found"        | In the Visual Studio Installer, choose Modify and tick "Desktop development with C++" |
| `rustup toolchain install` complains | Run `rustup self update`, then try again                                              |

Settings calls your build a `local build`. It does the same as a release, but its files are not identical byte for byte.

`pnpm check` runs all checks and tests, also on Linux with the packages in [`check.yml`](.github/workflows/check.yml). Do not
give an installer that you built on Linux to other people: it does not have
[all protections](SECURITY.md#how-to-check-this-in-the-code).

## How it is made

The program is written in Rust with [Tauri](https://tauri.app). WebView2, the browser engine of Microsoft, draws its windows.
[How it works](docs/HOW-IT-WORKS.md) gives an overview, and shows where to look in the code. Pull requests are not accepted
at the moment. Suggestions are welcome on Discord.

## Copyright

Copyright © 2026 trinitrotoluene. All rights reserved. The code is public so that you can read it and check it.

You can install and use the program, and build it for your own use. You can show it in streams and videos. Do not
publish copies or changed versions: share a link to this page instead.

The program is free and comes as it is, without a warranty. You use it at your own risk. As far as the law permits,
I am not liable for loss or damage that comes from it. [TERMS.txt](TERMS.txt) has the full text.

The libraries in the program have their own licences. You find them in `Third-party notices.txt`, in the folder of the
installed program.
