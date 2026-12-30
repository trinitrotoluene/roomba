use std::process::Command;

/// Every command of `commands.rs`. Each also needs its `allow-…` in the capability file of the windows
/// that may call it. Without this list every window could call every command, whatever those files say.
const COMMANDS: &[&str] = &[
    "catalogue",
    "close_lookup",
    "close_settings",
    "delete_plan",
    "dismiss_notices",
    "end_session",
    "get_plan",
    "get_screens",
    "get_view",
    "leave_overlay",
    "listen_for_key",
    "make_plan",
    "open_about",
    "open_link",
    "open_logs",
    "open_plan",
    "open_settings",
    "open_site_page",
    "pin_plan",
    "read",
    "report_area",
    "report_problem",
    "save_character",
    "save_key",
    "save_parts",
    "save_place",
    "save_section",
    "save_settings",
    "set_plan_filter",
    "set_plan_target",
    "sign_in",
    "sign_out",
    "start_session",
    "start_with_windows",
    "tell_parts",
    "tell_screens",
    "update",
];

fn main() {
    commit();
    only_system_libraries();
    trial_screens();
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(error) = tauri_build::try_build(attributes) {
        println!("cargo::error={error:#}");
    }
}

/// Windows takes the libraries that the program names from its own folder only, never from beside the program, which may
/// run in a folder where a page can put files. Microsoft's linker alone knows it: releases are made with that one, and
/// `scripts/check-release.mjs` reads it back.
fn only_system_libraries() {
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        println!("cargo::rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
}

/// `RUMTERM_TRIAL_SCREENS` names a folder of screens to build in, to try them out before the site has them. A release asks
/// the site, always.
fn trial_screens() {
    println!("cargo::rustc-check-cfg=cfg(trial_screens)");
    println!("cargo::rerun-if-env-changed=RUMTERM_TRIAL_SCREENS");
    let Ok(folder) = std::env::var("RUMTERM_TRIAL_SCREENS") else {
        return;
    };
    if std::env::var("GITHUB_SHA").is_ok() {
        println!("cargo::error=A release has no screens of its own: unset RUMTERM_TRIAL_SCREENS.");
        return;
    }
    println!("cargo::rerun-if-changed={folder}");
    println!("cargo::rustc-env=TRIAL_SCREENS={folder}");
    println!("cargo::rustc-cfg=trial_screens");
}

/// Tells the program which commit it is built from, and whether the release workflow built it.
fn commit() {
    println!("cargo::rerun-if-env-changed=GITHUB_SHA");
    let release = std::env::var("PROFILE").is_ok_and(|profile| profile == "release");
    if release {
        // Always run again: a changed file elsewhere in the repository makes the build "dirty".
        println!("cargo::rerun-if-changed=no-such-file");
    } else if let Some(log) = git(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "logs/HEAD",
    ]) {
        println!("cargo::rerun-if-changed={log}");
    }

    let ci = std::env::var("GITHUB_SHA").ok();
    let local = ci.is_none();
    let commit = ci
        .or_else(|| git(&["rev-parse", "HEAD"]))
        .unwrap_or_default();
    let dirty = git(&["status", "--porcelain"]).is_some_and(|changes| !changes.is_empty());
    println!("cargo::rustc-env=BUILD_COMMIT={commit}");
    println!("cargo::rustc-env=BUILD_DIRTY={dirty}");
    println!("cargo::rustc-env=BUILD_LOCAL={local}");
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned())
}
