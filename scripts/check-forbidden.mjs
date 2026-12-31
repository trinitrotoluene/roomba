// Refuses the calls that could get a player banned, and those that could run a program, anywhere in our sources.
// Comments may name them.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { fail, filesBelow, root, withoutComments } from "./lib.mjs";

const FORBIDDEN = [
  [/\b(SendInput|keybd_event|mouse_event)\b/, "sends input"],
  [
    /\b(Post|Send|SendNotify)(Thread)?Message(Timeout|Callback)?[AW]?\b/,
    "sends messages to windows",
  ],
  [/\bSetWindowsHook(Ex)?[AW]?\b/, "hooks other programs"],
  [/\b(RegisterRawInputDevices|GetAsyncKeyState|GetKeyboardState)\b/, "watches the keyboard"],
  [/\bOpenProcess\b/, "opens another process"],
  [
    /\b(Read|Write)ProcessMemory\b|\b(Nt|Zw)(Read|Write)VirtualMemory\b/,
    "touches another process's memory",
  ],
  [/\bVirtualAllocEx\b|\bCreateRemoteThread(Ex)?\b/, "injects into another process"],
  [
    /\b(BitBlt|StretchBlt|PrintWindow|DuplicateOutput1?|GraphicsCapture\w*)\b/,
    "captures the screen",
  ],
  [/\bset_focus\s*\(/, "may synthesise a key press: use platform::focus"],
  [
    /\bPredefinedMenuItem::(copy|cut|paste|select_all|undo|redo)\b/,
    "synthesises input when chosen",
  ],
  // What a compromised site would need of us to run something.
  [/\bprocess::Command\b|\bCommand::new\b/, "starts another program"],
  [/\b(ShellExecute(Ex)?|CreateProcess\w*|WinExec)[AW]?\b/, "starts another program"],
  [
    /\bopen::/,
    "starts whatever Windows has for an address or a file: only `open_page` in commands.rs may, by the plugin",
  ],
  [
    /\b(TcpListener|TcpSocket|UdpSocket|UnixListener|NamedPipeServer|ServerOptions)\b/,
    "lets others reach the program: only the listener of a sign-in may, on 127.0.0.1",
    "tests may",
  ],
  [/\b(LoadLibrary\w*|LoadPackagedLibrary|LdrLoadDll|libloading)\b/, "loads a library"],
  [/\bWin32_System_LibraryLoader\b/, "gives access to loading libraries"],
  [
    /\b(SetDefaultDllDirectories|SetDllDirectory[AW]?|AddDllDirectory)\b/,
    "changes where libraries come from",
  ],
  [
    /\b(add_capability|CapabilityBuilder|dynamic-acl|dynamic_acl)\b/,
    "lets a window call more while the program runs",
  ],
  [
    /\bCallDevToolsProtocolMethod\w*|\bDevToolsProtocolEventReceiver\b/,
    "acts in a page as if it were the player: only DEVTOOLS below may, to refuse file dialogs",
  ],
  [/\b(disable_drag_drop_handler|drag_and_drop)\b/, "lets files be dropped on a page"],
  [
    /\btauri_plugin_(?!(global_shortcut|single_instance)\b)\w+|\b(Updater|UpdaterBuilder|UpdaterExt)::|\.install\(/,
    "reaches the computer: only commands.rs and updates.rs may, by one line for each call",
  ],
  [
    /\b(additional_browser_arg\w*|WEBVIEW2_\w+|browser_extensions_enabled|devtools|open_devtools)\b/,
    "weakens the web view",
  ],
  [/\bWebview(Window)?Builder::(new|from_config)\b/, "makes a window past app_windows::builder"],
  // The features of the `windows` crate that hold them.
  [
    /Win32_UI_Input_KeyboardAndMouse|Win32_UI_Input_XboxController/,
    "gives access to sending input",
  ],
  [/Win32_System_(Diagnostics_Debug|Memory|Threading)\b/, "gives access to other processes"],
  [/Win32_Graphics_Gdi\b|\bGraphics_Capture\b/, "gives access to screen capture"],
];

// The Linux stub is never in the Windows program, where set_focus does harm.
const EXCEPT = {
  // Looked at once more below.
  "src-tauri/src/platform/windows.rs": /^CallDevToolsProtocolMethod(CompletedHandler)?$/,
  "src-tauri/src/platform/stub.rs": /set_focus/,
  // Only in the lock test, which is never released (scripts/check-release.mjs).
  "src-tauri/src/platform/lock_test.rs": /LoadLibraryW|CallDevToolsProtocolMethod/,
  "src-tauri/src/lock_test.rs": /^(TcpListener|UdpSocket)$/,
  "src-tauri/src/lock_test/trap.rs": /^TcpListener$/,
  // Only for tests.
  "crates/core/src/api/fake.rs": /^TcpListener$/,
};

// Whole lines, each allowed once.
const FINE = {
  // The web view's own call of that name presses nothing: it only passes the keyboard on inside our window.
  "src-tauri/src/platform/windows.rs": [
    "    page.set_focus()",
    'windows::core::link!("kernel32.dll" "system" fn SetDefaultDllDirectories(folders: u32) -> windows::core::BOOL);',
    "    unsafe { SetDefaultDllDirectories(WINDOWS_OWN_FOLDER) }.as_bool()",
  ],
  "src-tauri/src/app_windows.rs": ["    WebviewWindowBuilder::new(app, label, page)"],
  "src-tauri/src/commands.rs": [
    "    tauri_plugin_opener::open_path(folder, None::<&str>).map_err(|error| {",
    "    tauri_plugin_opener::open_url(page.as_str(), None::<&str>)",
  ],
  // What the core brought, once the library finds the owner's signature on it.
  "src-tauri/src/updates.rs": [
    "use tauri_plugin_updater::{Config, Update, UpdaterBuilder, UpdaterExt};",
    "    tauri_plugin_updater::Builder::new().pubkey(key).build()",
    "        .and_then(UpdaterBuilder::build)",
    "        let done = update.install(file).map_err(|error| error.to_string());",
  ],
  // The one that waits for the browser, only during a sign-in. On 127.0.0.1: no other computer can reach it.
  "crates/core/src/auth/listener.rs": [
    "use tokio::net::{TcpListener, TcpStream};",
    "    socket: TcpListener,",
    "        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;",
  ],
  // The core asks the shell for it.
  "crates/core/src/backend.rs": [
    "                self.updates.as_ref()?.install(&release, quietly);",
    "        if let Err(error) = self.installer.install(release, &file, quietly) {",
  ],
  "src-tauri/src/updates/tests.rs": [
    "        let window = WebviewWindowBuilder::new(&app, label, page);",
  ],
  // Asks git for the commit while building; it is no part of the program.
  "src-tauri/build.rs": [
    "use std::process::Command;",
    '    let output = Command::new("git").args(arguments).output().ok()?;',
  ],
};

// The one use of the developer tools' protocol, without spaces: no dialog lets the player choose a file for a page. The first
// is what the second needs to take effect. Each once, and no other.
const DEVTOOLS = [
  'page.CallDevToolsProtocolMethod(w!("Page.enable"),w!("{}"),&enabled)',
  'same.CallDevToolsProtocolMethod(w!("Page.setInterceptFileChooserDialog"),how,&refuses,)',
];
{
  const path = "src-tauri/src/platform/windows.rs";
  let code = withoutComments(await readFile(join(root, path), "utf8")).replace(/\s+/g, "");
  for (const call of DEVTOOLS) {
    if (!code.includes(call)) fail(`${path}: file dialogs aren't refused by ${call}.`);
    code = code.replace(call, "");
  }
  if (/CallDevToolsProtocolMethod(?!CompletedHandler)/.test(code)) {
    fail(`${path}: calls the developer tools for something else than refusing file dialogs.`);
  }
}

/** The lines between which they are. */
function testsIn(lines) {
  const start = lines.findIndex(
    (line, index) => line === "mod tests {" && lines[index - 1] === "#[cfg(test)]",
  );
  return start === -1 ? [0, 0] : [start, lines.indexOf("}", start)];
}

const sources = [
  ...(await filesBelow("crates")),
  ...(await filesBelow("src-tauri")),
  ...(await filesBelow("ui/src")),
].filter((path) => /\.(rs|toml|tsx?)$/.test(path) && !path.startsWith("src-tauri/gen/"));

for (const path of [...sources, "Cargo.toml"]) {
  const text = await readFile(join(root, path), "utf8");
  const code = path.endsWith(".toml") ? text.replace(/^\s*#.*$/gm, "") : withoutComments(text);
  const lines = code.split("\n");
  const fine = [...(FINE[path] ?? [])];
  // Lines of a `mod tests` in the file of what it tests.
  const [start, end] = testsIn(lines);
  lines.forEach((line, index) => {
    const allowed = fine.indexOf(line);
    if (allowed !== -1) {
      fine.splice(allowed, 1);
      return;
    }
    for (const [pattern, why, testsMay] of FORBIDDEN) {
      if (testsMay && index > start && index < end) continue;
      const found = pattern.exec(line);
      if (found && !EXCEPT[path]?.test(found[0])) {
        fail(`${path}:${index + 1}: ${found[0].trim()} ${why}.`);
      }
    }
  });
}
