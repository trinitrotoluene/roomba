//! The refusals that keep whoever took over the site or the repository from running a program of theirs.

use semver::Version;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewUrl, WebviewWindowBuilder};

use super::*;

/// Made for these tests. The key that signed them is gone, and all it ever signed is `FILE`.
const TEST_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IENBNUJENkM0MjJBMkYzRUUKUldUdTg2SWl4TlpieWtDbXYyY2Nwa0dObnBrOWRHSjQwVi8yenNuWHhXaUJZTTNyNzh6Ykw3cFYK";
const FILE: &[u8] = b"an installer";
/// As version 9.0.0.
const SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUdTg2SWl4TlpieW5ZaGR3QWp6VFJkdStQUnVMTU41V01qOElQVzZiV216aCtBVkdQK1ZacVIvUmlCUGJyS0ZhYmNCMlJmZ24ydmZXTTNFRnRqVUVqV3JuM2RQWS8reVFNPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Mjk1OTQzCWZpbGU6c2V0dXAuZXhlCXZlcnNpb246OS4wLjAKUjVVdzFDQlJCYXBCamZTZmdNZHBLNFJpNUQ0amFueStyeGxtdldDbDNiaXRRNTV3QSs5M0hFblArZnVzTkZtc1Nsek9rRGx4OEtIWHdSRDVDMGM1Qnc9PQo=";
const SIGNED_AS_8: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUdTg2SWl4TlpieXNQekpoM2Q2RlcxOW9XNG8yZGxja3RqanBaSWxNM1NpQ0E4dklwNGZJR1ZHeXowTkwxdExsRG1GOURGSElRSkQ0eG5LUmF0dWVUV0FXbHU1OWVndFFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Mjk1OTYxCWZpbGU6c2V0dXAuZXhlCXZlcnNpb246OC4wLjAKK0pzVXJrSU8xVmZENE9KWWVoeEFwQVZFb2dzWEJmUkRsOUU4ZTZUTEduTit3aW04MWhXNlJLU2wzVXRyYmM2S2tDRWs5OHFmZmxxTGUrczlsU1dwQ0E9PQo=";
const SIGNED_WITHOUT_A_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUdTg2SWl4TlpieW9heitpdlYyVms0Yzk5R0ZhTkN0TXhmVkUwaC85L01vVXlNVDMyU0tKVHdNR21UakY4YWVrMW82b09LNi91TXJZclU1bUhMY1B4VU9pNnQzdUVxbVE4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Mjk1OTQzCWZpbGU6c2V0dXAuZXhlCjV4Qmo4WlJja2hpTkRoQ0dlT0NMOWNZdDJkOWdpRzZhaWhSODZObStvSXZaT21zMVNNRlcydmI4NFh4QWJKcm1HS1NodkJYZy9hMkhYY25Menh6S0NnPT0K";
const SIGNED_BY_ANOTHER: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSVFRYL2MrUVZ5L0pSaVNncm44bTdyR3U3UlhpVkdGQUw3ekU5THZqNlZSMlkzK3FjdEs4V2NpcGQ4dVIweTJlVUZ1ejFJSHd6Yk45d293R0JMY3REdzhQYml5SzVWdGc4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Mjk1OTQ0CWZpbGU6c2V0dXAuZXhlCXZlcnNpb246OS4wLjAKMkhFTmpiZVN4aElwZFNmQzBmeUNPY2hWM21ndzU1VEEraE9nTXM5S3oyTGZSdDByNUUxVjlRQllnSUZkODI1bElFR2Z1SkxkYXlJZFNmeXg0Z2dtQ2c9PQo=";

/// The program's own configuration and windows' rights, with that key.
fn app() -> App<MockRuntime> {
    mock_builder()
        .plugin(plugin(TEST_KEY))
        .build(crate::context())
        .unwrap()
}

fn check(version: &str, signature: &str, file: &[u8]) -> Result<(), String> {
    let release = Release {
        version: Version::parse(version).unwrap(),
        address: "https://example.com/setup.exe".parse().unwrap(),
        signature: signature.to_owned(),
        important: false,
    };
    ByLibrary(app().handle().clone()).check(&release, file)
}

#[test]
fn only_what_the_owner_signed_as_that_very_version_is_taken() {
    assert_eq!(check("9.0.0", SIGNED, FILE), Ok(()));

    let refused = |version, signature, file: &[u8]| check(version, signature, file).unwrap_err();
    let changed = refused("9.0.0", SIGNED, b"an installes");
    assert!(changed.contains("verification failed"), "{changed}");
    let other = refused("9.0.0", SIGNED_BY_ANOTHER, FILE);
    assert!(other.contains("different key"), "{other}");
    // An old version of ours with a hole in it, given out as a new one.
    let old = refused("9.0.0", SIGNED_AS_8, FILE);
    assert!(old.contains("8.0.0"), "{old}");
    let unnamed = refused("9.0.0", SIGNED_WITHOUT_A_VERSION, FILE);
    assert!(unnamed.contains("version"), "{unnamed}");
    // Truly signed, but no newer than this one.
    assert_eq!(refused("0.0.1", SIGNED, FILE), "it isn't newer");
    assert_eq!(
        refused(env!("CARGO_PKG_VERSION"), SIGNED, FILE),
        "it isn't newer"
    );
}

/// Empty until the maintainer has made it. A broken one would refuse every update.
#[test]
fn the_built_in_key_is_none_or_a_key() {
    let key = KEY.trim();
    assert_ne!(key, TEST_KEY);
    if !key.is_empty() {
        let app = mock_builder()
            .plugin(plugin(key))
            .build(crate::context())
            .unwrap();
        let release = Release {
            version: Version::new(9, 0, 0),
            address: "https://example.com/setup.exe".parse().unwrap(),
            signature: SIGNED.to_owned(),
            important: false,
        };
        let error = ByLibrary(app.handle().clone())
            .check(&release, FILE)
            .unwrap_err();
        assert!(error.contains("different key"), "{error}");
    }
}

/// What this window's page hears when it calls that command. No command of ours is there to answer: one that is allowed
/// isn't found.
fn answer(app: &App<MockRuntime>, label: &str, command: &str) -> String {
    let window = app.get_webview_window(label).unwrap();
    let request = InvokeRequest {
        cmd: command.to_owned(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: window.url().unwrap(),
        body: InvokeBody::default(),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    get_ipc_response(&window, request).unwrap_err().to_string()
}

fn app_with_windows() -> App<MockRuntime> {
    let app = app();
    let remote = WebviewUrl::External("https://attacker.example/".parse().unwrap());
    for (label, page) in [
        ("settings", WebviewUrl::default()),
        ("overlay", WebviewUrl::default()),
        ("lookup", WebviewUrl::default()),
        ("remote", remote),
    ] {
        let window = WebviewWindowBuilder::new(&app, label, page);
        window.build().unwrap();
    }
    app
}

#[test]
fn no_window_can_call_the_librarys_own_commands() {
    let app = app_with_windows();
    for label in ["settings", "overlay", "lookup", "remote"] {
        for command in ["check", "download", "install", "download_and_install"] {
            let answer = answer(&app, label, &format!("plugin:updater|{command}"));
            assert!(
                answer.contains("not allowed"),
                "{label} {command}: {answer}"
            );
        }
    }
}

/// Which window may call what, `scripts/check-locks.mjs` holds. This shows that it counts.
#[test]
fn a_window_can_call_its_own_commands_alone_and_a_page_from_outside_none() {
    let app = app_with_windows();
    for (command, its) in [
        ("save_settings", "settings"),
        ("update", "settings"),
        ("open_link", "overlay"),
        ("read", "lookup"),
    ] {
        for label in ["settings", "overlay", "lookup", "remote"] {
            let answer = answer(&app, label, command);
            let expected = if label == its {
                "not found"
            } else {
                "not allowed"
            };
            assert!(answer.contains(expected), "{label} {command}: {answer}");
        }
    }
    // Those of every window of ours.
    for command in ["get_view", "report_problem"] {
        let answer = answer(&app, "remote", command);
        assert!(answer.contains("not allowed"), "{command}: {answer}");
    }
}
