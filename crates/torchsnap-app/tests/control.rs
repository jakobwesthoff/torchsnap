// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The control channel against the built `torchsnap` binary, in isolation
//! mode: every instance runs on a throw-away profile
//! (`TORCHSNAP_PROFILE_DIR`) as a test instance (`TORCHSNAP_TEST_INSTANCE`,
//! which switches the control channel on), so it never reads or writes the
//! user's own profile and takes no global shortcut.
//!
//! The tests start real GPUI processes and open a launcher panel on
//! screen, so they are `#[ignore]`d and run through `just test-control`,
//! which holds a machine-wide lock and builds the binary with the
//! `window-screenshot` feature.

#![cfg(target_os = "macos")]
// This file starts processes, waits on real sockets and has no GPUI or
// logger of its own to use instead.
#![expect(
    clippy::disallowed_methods,
    reason = "a harness of real processes that polls their sockets"
)]

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;
use torchsnap_platform::macos::single_instance::{
    CONTROL_PRIVATE_DIR_RESERVE, prepare_socket_dir, socket_path,
};

/// How long an instance may take to answer `status` with `ready: true`.
const START_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a state that follows a command asynchronously may take.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(15);

// =========================================================
// The instance under test
// =========================================================

/// A running app on its own profile. Dropping it ends the process and
/// removes the profile and the socket directory.
struct Instance {
    child: Child,
    profile: TempDir,
    socket: PathBuf,
}

impl Instance {
    fn start() -> Self {
        Self::start_after(|_| {})
    }

    /// Starts an instance after `prepare` ran with the control socket's
    /// path, whose directory exists by then.
    fn start_after(prepare: impl FnOnce(&Path)) -> Self {
        Self::start_with(
            json!({"welcome.seenRevision": 999, "updates.automaticChecks": false}),
            prepare,
        )
    }

    /// Starts an instance whose `settings.json` holds `settings`.
    fn start_with(settings: Value, prepare: impl FnOnce(&Path)) -> Self {
        // `/tmp` keeps the profile's own path short; a test profile is
        // never the system temporary directory, whose path is long.
        let profile = tempfile::Builder::new()
            .prefix("ts-control-")
            .tempdir_in("/tmp")
            .expect("a profile directory under /tmp");
        let app_data = profile.path().join("data/app.torchsnap");
        std::fs::create_dir_all(&app_data).expect("the app data directory");
        // The default seeds a seen welcome window and no update checks,
        // which keep the instance from opening a window or reaching the
        // network on its own.
        std::fs::write(app_data.join("settings.json"), settings.to_string())
            .expect("the seeded settings");

        // The directory belongs to this user, which is how the socket's
        // location is found without asking the system for the user id.
        let uid = std::fs::metadata(profile.path())
            .expect("the profile exists")
            .uid();
        let socket = socket_path(
            Some(profile.path()),
            &app_data,
            uid,
            "control.sock",
            CONTROL_PRIVATE_DIR_RESERVE,
        );
        prepare_socket_dir(&socket, uid).expect("the socket directory");
        prepare(&socket);

        let log = File::create(profile.path().join("app.log")).expect("a log file");
        let child = Command::new(env!("CARGO_BIN_EXE_torchsnap"))
            .env("TORCHSNAP_PROFILE_DIR", profile.path())
            .env("TORCHSNAP_TEST_INSTANCE", "1")
            .env_remove("TORCHSNAP_GPUI_SHOW")
            .env_remove("TORCHSNAP_GPUI_QUERY")
            .stdout(Stdio::from(log.try_clone().expect("a second handle")))
            .stderr(Stdio::from(log))
            .spawn()
            .expect("the binary starts");

        let mut instance = Self {
            child,
            profile,
            socket,
        };
        instance.wait_until_ready();
        instance
    }

    fn app_log(&self) -> String {
        std::fs::read_to_string(self.profile.path().join("app.log")).unwrap_or_default()
    }

    fn wait_until_ready(&mut self) {
        let deadline = Instant::now() + START_TIMEOUT;
        while Instant::now() < deadline {
            if let Ok(Some(status)) = self.child.try_wait() {
                panic!(
                    "the app exited with {status} before it was ready:\n{}",
                    self.app_log()
                );
            }
            if let Some(reply) = self.try_call("status", Value::Null)
                && reply["result"]["ready"] == true
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the app was not ready in time:\n{}", self.app_log());
    }

    /// One request and its reply, `None` while nothing answers.
    fn try_call(&self, method: &str, params: Value) -> Option<Value> {
        let mut stream = UnixStream::connect(&self.socket).ok()?;
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .expect("a read timeout");
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        writeln!(stream, "{request}").ok()?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }

    fn reply(&self, method: &str, params: Value) -> Value {
        self.try_call(method, params)
            .unwrap_or_else(|| panic!("{method} got no answer:\n{}", self.app_log()))
    }

    /// The `result` of a call that must succeed.
    fn call(&self, method: &str, params: Value) -> Value {
        let reply = self.reply(method, params);
        assert!(reply.get("error").is_none(), "{method} failed: {reply}");
        reply["result"].clone()
    }

    /// The `error` of a call that must fail.
    fn call_error(&self, method: &str, params: Value) -> Value {
        let reply = self.reply(method, params);
        assert!(reply.get("result").is_none(), "{method} succeeded: {reply}");
        reply["error"].clone()
    }

    fn visible(&self) -> bool {
        self.call("status", Value::Null)["visible"] == true
    }

    fn eventually(&self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + SETTLE_TIMEOUT;
        while Instant::now() < deadline {
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{what} did not happen in time:\n{}", self.app_log());
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
        // The socket directory lives next to `/tmp`, outside the profile.
        if let Some(dir) = self.socket.parent()
            && dir.starts_with("/tmp")
            && dir
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("torchsnap-"))
        {
            std::fs::remove_dir_all(dir).ok();
        }
    }
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

// =========================================================
// The methods the benches call, with today's shapes
// =========================================================

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn status_and_info_answer_with_todays_shapes() {
    let app = Instance::start();

    let status = app.call("status", Value::Null);
    assert_eq!(
        keys(&status),
        ["focused", "ready", "shownCount", "targetMonitor", "visible"]
    );
    assert_eq!(status["ready"], true);
    assert_eq!(status["visible"], false);
    assert_eq!(status["shownCount"], 0);

    let info = app.call("info", Value::Null);
    assert_eq!(
        keys(&info),
        [
            "dataDir",
            "display",
            "gitHash",
            "pid",
            "socketPath",
            "trayId",
            "version"
        ]
    );
    assert_eq!(info["pid"], app.child.id());
    assert!(
        !info["gitHash"].as_str().expect("a string").is_empty() && info["gitHash"] != "gpui",
        "{info}"
    );
    assert_eq!(
        Path::new(info["dataDir"].as_str().expect("a string")),
        app.profile.path().join("data/app.torchsnap")
    );
    assert_eq!(
        Path::new(info["socketPath"].as_str().expect("a string")),
        app.socket
    );
    assert_eq!(info["display"], Value::Null);
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn the_launcher_methods_drive_the_launcher() {
    let app = Instance::start();

    app.call("show", Value::Null);
    app.eventually("the launcher showing", Instance::visible);
    assert_eq!(app.call("status", Value::Null)["shownCount"], 1);

    let snapshot = app.call("snapshot", Value::Null);
    assert_eq!(
        keys(&snapshot),
        [
            "contentVisible",
            "gadgetView",
            "inlineView",
            "inlineViewSelected",
            "inputFocused",
            "query",
            "results",
            "searching",
            "selectedIndex"
        ]
    );

    assert_eq!(
        app.call("query", json!({"text": "abc"})),
        json!({"ok": true})
    );
    app.eventually("the query arriving", |app| {
        app.call("snapshot", Value::Null)["query"] == "abc"
    });

    let windows = app.call("windows", Value::Null);
    let labels: Vec<&str> = windows["windows"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|window| window["label"].as_str().expect("a label"))
        .collect();
    assert_eq!(labels, ["main"]);
    assert_eq!(
        keys(&windows["windows"][0]),
        ["focused", "label", "title", "visible"]
    );

    app.call("hide", Value::Null);
    app.eventually("the launcher hiding", |app| !app.visible());
    assert_eq!(
        app.call("snapshot", Value::Null)["query"],
        "abc",
        "hide keeps the query"
    );

    app.call("show", Value::Null);
    app.eventually("the launcher showing again", Instance::visible);
    app.call("dismiss", Value::Null);
    app.eventually("the launcher dismissed", |app| !app.visible());
    assert_eq!(
        app.call("snapshot", Value::Null)["query"],
        "",
        "dismiss clears the query"
    );

    app.call("toggle", Value::Null);
    app.eventually("the toggle showing", Instance::visible);
    app.call("toggle", Value::Null);
    app.eventually("the toggle hiding", |app| !app.visible());
    assert_eq!(app.call("status", Value::Null)["shownCount"], 3);
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn a_method_that_does_not_exist_is_not_found() {
    let app = Instance::start();

    let error = app.call_error("window.explode", Value::Null);

    assert_eq!(error["code"], -32601);
}

// =========================================================
// Windows
// =========================================================

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn the_launcher_opens_snapshots_and_closes_as_a_window() {
    let app = Instance::start();

    assert_eq!(
        app.call("window.open", json!({"id": "main"})),
        json!({"ok": true})
    );
    app.eventually("the launcher showing", Instance::visible);

    let window = app.call("window.snapshot", json!({"id": "main"}));
    assert_eq!(window, app.call("snapshot", Value::Null));
    assert_eq!(
        window,
        app.call("window.snapshot", json!({"id": "launcher"}))
    );

    assert_eq!(
        app.call("window.close", json!({"id": "main"})),
        json!({"closed": true})
    );
    app.eventually("the launcher hiding", |app| !app.visible());
    let error = app.call_error("window.snapshot", json!({"id": "main"}));
    assert_eq!(error["code"], -1);
    assert!(
        error["message"]
            .as_str()
            .expect("a message")
            .contains("not open"),
        "{error}"
    );
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn window_commands_refuse_what_they_cannot_do() {
    let app = Instance::start();

    for (method, params) in [
        ("window.open", json!({})),
        ("window.open", json!({"id": "nowhere"})),
        ("window.close", json!({"id": "nowhere"})),
        ("window.snapshot", json!({"id": "nowhere"})),
        (
            "window.screenshot",
            json!({"id": "main", "path": "relative.png"}),
        ),
        ("window.screenshot", json!({"id": "main"})),
    ] {
        let error = app.call_error(method, params.clone());
        assert_eq!(error["code"], -1, "{method} {params}: {error}");
    }
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn a_window_screenshot_writes_a_png() {
    let app = Instance::start();
    app.call("window.open", json!({"id": "main"}));
    app.eventually("the launcher showing", Instance::visible);
    let path = app.profile.path().join("launcher.png");

    let reply = app.reply(
        "window.screenshot",
        json!({"id": "main", "path": path.to_str().expect("a UTF-8 path")}),
    );

    if cfg!(feature = "window-screenshot") {
        assert_eq!(
            reply["result"]["path"],
            path.to_str().expect("a UTF-8 path"),
            "{reply}"
        );
        let bytes = std::fs::read(&path).expect("the screenshot exists");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "not a PNG");
        assert!(bytes.len() > 200, "{} bytes", bytes.len());
        // The launcher's card is opaque, so a picture that shows it has
        // painted pixels; an empty frame is fully transparent.
        let picture = image::load_from_memory(&bytes)
            .expect("the file decodes")
            .to_rgba8();
        assert!(
            picture.width() > 100 && picture.height() > 20,
            "{picture:?}"
        );
        assert!(
            picture.pixels().any(|pixel| pixel.0[3] == 255),
            "the screenshot has no opaque pixel"
        );
    } else {
        assert_eq!(reply["error"]["code"], -1, "{reply}");
        assert!(
            reply["error"]["message"]
                .as_str()
                .expect("a message")
                .contains("window-screenshot"),
            "{reply}"
        );
        assert!(!path.exists());
    }
}

// =========================================================
// Isolation
// =========================================================

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn two_instances_on_two_profiles_do_not_interfere() {
    let first = Instance::start();
    let second = Instance::start();

    let (a, b) = (
        first.call("info", Value::Null),
        second.call("info", Value::Null),
    );
    assert_ne!(
        a["pid"], b["pid"],
        "the second start was forwarded to the first"
    );
    assert_ne!(a["socketPath"], b["socketPath"]);
    assert_ne!(a["dataDir"], b["dataDir"]);

    first.call("show", Value::Null);
    first.eventually("the first launcher showing", Instance::visible);
    assert!(!second.visible(), "a show on one profile reached the other");
    assert_eq!(second.call("status", Value::Null)["shownCount"], 0);
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn a_socket_a_predecessor_still_holds_is_taken_over() {
    // The fake predecessor listens but never answers, as an instance that
    // is quitting would not.
    let mut predecessor = None;
    let app = Instance::start_after(|socket| {
        predecessor = Some(UnixListener::bind(socket).expect("the predecessor binds"));
    });

    assert_eq!(app.call("status", Value::Null)["ready"], true);
    drop(predecessor);
    assert_eq!(
        app.call("info", Value::Null)["pid"],
        app.child.id(),
        "the answer came from the new instance"
    );
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn a_socket_a_late_predecessor_removed_is_bound_again() {
    let app = Instance::start();

    std::fs::remove_file(&app.socket).expect("the predecessor unlinks the path");

    app.eventually("the socket being bound again", |app| {
        app.try_call("status", Value::Null)
            .is_some_and(|reply| reply["result"]["ready"] == true)
    });
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn a_fresh_profile_opens_the_welcome_on_its_first_page() {
    // No `welcome.seenRevision`: a first start. Checks stay off so the
    // instance reaches no network.
    let app = Instance::start_with(json!({"updates.automaticChecks": false}), |_| {});

    app.eventually("the welcome opening", |app| {
        app.call("windows", Value::Null)["windows"]
            .as_array()
            .expect("a list")
            .iter()
            .any(|window| window["label"] == "welcome")
    });
    let welcome = app.call("window.snapshot", json!({"id": "welcome"}));
    assert_eq!(welcome["page"], 1);
    assert_eq!(welcome["pages"], 4);
    assert_eq!(welcome["heading"], "Welcome to Torchsnap");
    assert_eq!(welcome["canGoBack"], false);
    assert_eq!(welcome["automaticChecks"], false);

    // It cannot be closed before it finished.
    assert_eq!(
        app.call("window.close", json!({"id": "welcome"})),
        json!({"closed": false})
    );
}
