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
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

/// How long an instance may take to answer `status` with `ready: true`.
const START_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a state that follows a command asynchronously may take.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(15);

// =========================================================
// The instance under test
// =========================================================

/// A running app on its own profile. Dropping it ends the process and
/// removes the profile with the sockets in it.
struct Instance {
    child: Child,
    profile: TempDir,
    socket: PathBuf,
}

impl Instance {
    fn start() -> Self {
        Self::start_after(|_| {})
    }

    /// Starts an instance whose seeded settings also hold `extra`, an
    /// object of setting keys.
    fn start_with_settings(extra: Value) -> Self {
        Self::start_configured(extra, |_| {})
    }

    /// Starts an instance after `prepare` ran with the control socket's
    /// path, whose directory exists by then.
    fn start_after(prepare: impl FnOnce(&Path)) -> Self {
        Self::start_configured(json!({}), prepare)
    }

    /// Starts an instance with the default seed plus `extra_settings`.
    /// A seen welcome window and no update checks keep the instance from
    /// opening a window or reaching the network on its own.
    fn start_configured(extra_settings: Value, prepare: impl FnOnce(&Path)) -> Self {
        let mut settings = json!({"welcome.seen_revision": 999, "updates.automatic_checks": false});
        settings
            .as_object_mut()
            .expect("an object")
            .extend(extra_settings.as_object().expect("an object").clone());
        Self::start_with(settings, prepare)
    }

    /// Starts an instance whose `settings.json` holds exactly `settings`.
    fn start_with(settings: Value, prepare: impl FnOnce(&Path)) -> Self {
        // `/tmp` keeps the profile's own path short; a test profile is
        // never the system temporary directory, whose path is long.
        let profile = tempfile::Builder::new()
            .prefix("ts-control-")
            .tempdir_in("/tmp")
            .expect("a profile directory under /tmp");
        let app_config = profile.path().join("config/app.torchsnap");
        std::fs::create_dir_all(&app_config).expect("the app config directory");
        std::fs::write(app_config.join("settings.json"), settings.to_string())
            .expect("the seeded settings");

        // A profile keeps its sockets in its own run directory, which the
        // app creates at its start; `prepare` may need it earlier.
        let run_dir = profile.path().join("run");
        std::fs::create_dir_all(&run_dir).expect("the run directory");
        let socket = run_dir.join("control.sock");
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
            // Longer than `run` waits for its action.
            .set_read_timeout(Some(Duration::from_secs(30)))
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

    /// How often the launcher was shown. A window is visible as soon as
    /// it is open, and counts once its panel is ordered front, a turn of
    /// the app's event loop later.
    fn shown_count(&self) -> u64 {
        self.call("status", Value::Null)["shown_count"]
            .as_u64()
            .expect("a count")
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
        torchsnap_base::best_effort::discard(self.child.kill(), "test cleanup");
        torchsnap_base::best_effort::discard(self.child.wait(), "test cleanup");
    }
}

/// The entry of `label` in a `windows` answer.
fn window_entry<'a>(answer: &'a Value, label: &str) -> &'a Value {
    answer["windows"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|window| window["label"] == label)
        .unwrap_or_else(|| panic!("no entry for '{label}' in {answer}"))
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
        ["focused", "ready", "shown_count", "visible"]
    );
    assert_eq!(status["ready"], true);
    assert_eq!(status["visible"], false);
    assert_eq!(status["shown_count"], 0);

    let info = app.call("info", Value::Null);
    assert_eq!(
        keys(&info),
        [
            "data_dir",
            "display",
            "git_hash",
            "pid",
            "socket_path",
            "tray_id",
            "version"
        ]
    );
    assert_eq!(info["pid"], app.child.id());
    assert!(
        !info["git_hash"].as_str().expect("a string").is_empty() && info["git_hash"] != "gpui",
        "{info}"
    );
    assert_eq!(
        Path::new(info["data_dir"].as_str().expect("a string")),
        app.profile.path().join("data/app.torchsnap")
    );
    assert_eq!(
        Path::new(info["socket_path"].as_str().expect("a string")),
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
    app.eventually("the launcher counted", |app| app.shown_count() == 1);

    let snapshot = app.call("snapshot", Value::Null);
    assert_eq!(
        keys(&snapshot),
        [
            "content_visible",
            "gadget_view",
            "inline_view",
            "inline_view_selected",
            "input_focused",
            "query",
            "results",
            "searching",
            "selected_index"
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
    assert_eq!(
        labels,
        ["devtools", "main", "settings", "update", "welcome"]
    );
    let main = window_entry(&windows, "main");
    assert_eq!(keys(main), ["focused", "label", "open", "title"]);
    assert_eq!(main["open"], true);
    assert_eq!(main["title"], "Torchsnap");
    assert_eq!(window_entry(&windows, "settings")["open"], false);
    assert_eq!(window_entry(&windows, "update")["title"], "Software Update");

    app.call("hide", Value::Null);
    app.eventually("the launcher hiding", |app| !app.visible());
    assert_eq!(
        app.call("snapshot", Value::Null)["query"],
        "abc",
        "hide keeps the query"
    );
    let hidden = app.call("windows", Value::Null);
    assert_eq!(window_entry(&hidden, "main")["open"], false, "{hidden}");
    assert_eq!(window_entry(&hidden, "main")["title"], "Torchsnap");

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
    assert_eq!(app.shown_count(), 3);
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
fn view_trace_hands_out_the_steps_after_a_cursor() {
    let app = Instance::start();
    app.call("show", Value::Null);
    app.eventually("the launcher showing", Instance::visible);
    let cursor = app.call("view.trace", Value::Null)["next"]
        .as_u64()
        .expect("a cursor");

    app.call("query", json!({"text": "abc"}));

    app.eventually("the text change recorded", |app| {
        let answer = app.call("view.trace", json!({"since": cursor}));
        answer["events"].as_array().is_some_and(|events| {
            events
                .iter()
                .any(|event| event["step"] == "text_changed" && event["query"] == "abc")
        })
    });
    let answer = app.call("view.trace", json!({"since": cursor}));
    assert_eq!(answer["dropped"], 0);
    assert!(answer["next"].as_u64().expect("a cursor") > cursor);
    let error = app.call_error("view.trace", json!({"since": u64::MAX}));
    assert_eq!(error["code"], -1, "{error}");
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
    app.eventually("the launcher counted", |app| app.shown_count() == 1);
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
// Search results
// =========================================================

impl Instance {
    /// Shows the launcher and returns once it is visible.
    fn show_launcher(&self) {
        self.call("show", Value::Null);
        self.eventually("the launcher showing", Instance::visible);
        self.eventually("the launcher counted", |app| app.shown_count() >= 1);
    }

    /// Types `text` and waits for a settled snapshot of that text in which
    /// `wanted` holds. The gadgets index apps and settings panes in the
    /// background after the start, so a search that ran too early misses
    /// them: the query is cleared and typed again every few seconds.
    fn search_until(&self, text: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + START_TIMEOUT;
        let mut last = Value::Null;
        while Instant::now() < deadline {
            self.call("query", json!({"text": ""}));
            self.call("query", json!({"text": text}));
            let round = Instant::now() + Duration::from_secs(3);
            while Instant::now() < round {
                let snapshot = self.call("snapshot", Value::Null);
                if snapshot["query"] == text && snapshot["searching"] == false && wanted(&snapshot)
                {
                    return snapshot;
                }
                last = snapshot;
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        panic!(
            "no result for {text:?} in time; the last snapshot:\n{last:#}\n{}",
            self.app_log()
        );
    }
}

/// The first result of `snapshot` whose title is `title`.
fn result_titled<'a>(snapshot: &'a Value, title: &str) -> Option<&'a Value> {
    snapshot["results"]
        .as_array()?
        .iter()
        .find(|entry| entry["title"] == title)
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn an_application_is_found_with_its_icon() {
    let app = Instance::start();
    app.show_launcher();

    let snapshot = app.search_until("safari", |snapshot| {
        result_titled(snapshot, "Safari").is_some_and(|entry| {
            entry["icon"]
                .as_str()
                .is_some_and(|icon| icon.starts_with("asset:"))
        })
    });

    let safari = result_titled(&snapshot, "Safari").expect("the result exists");
    assert_eq!(safari["source"], "app-torchsnap-launcher", "{safari}");
    assert!(
        safari["actions"]
            .as_array()
            .expect("a list")
            .contains(&json!("primary")),
        "{safari}"
    );
}

/// Pressing Enter on the entry would open the real System Settings app,
/// and the control channel has no method that resolves a result's action
/// without running it. The test therefore stops before the launch: it
/// shows that the pane is found, selected and bound to the primary slot,
/// which is the slot Enter runs.
#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn a_settings_pane_is_found_and_ready_to_open() {
    let app = Instance::start();
    app.show_launcher();

    let snapshot = app.search_until("displays", |snapshot| {
        result_titled(snapshot, "Displays").is_some()
    });

    let index = snapshot["results"]
        .as_array()
        .expect("a list")
        .iter()
        .position(|entry| entry["title"] == "Displays")
        .expect("the result exists");
    let pane = &snapshot["results"][index];
    assert_eq!(pane["source"], "app-torchsnap-system-preferences", "{pane}");
    assert_eq!(pane["actions"], json!(["primary"]), "{pane}");
    assert!(pane["icon"].is_string(), "{pane}");
    assert!(app.visible(), "nothing ran, so the launcher stays");
    let windows = app.call("windows", Value::Null);
    assert_eq!(windows["windows"].as_array().expect("a list").len(), 5);
    assert_eq!(window_entry(&windows, "main")["open"], true, "{windows}");
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn an_entry_is_selected_and_run_and_says_what_became_of_it() {
    let app = Instance::start();
    app.show_launcher();
    let entry = json!({"source": "app-torchsnap-builtin-commands", "id": "settings"});
    app.search_until("settings", |snapshot| {
        let results = snapshot["results"].as_array().expect("a list");
        results
            .iter()
            .any(|result| result["source"] == entry["source"] && result["id"] == entry["id"])
    });

    assert_eq!(app.call("select", entry.clone()), json!({"ok": true}));
    let snapshot = app.call("snapshot", Value::Null);
    let selected = snapshot["selected_index"].as_u64().expect("a selection");
    let selected = &snapshot["results"][usize::try_from(selected).expect("a small index")];
    assert_eq!(selected["id"], "settings", "{snapshot}");

    let mut run = entry;
    run["slot"] = json!("primary");
    assert_eq!(app.call("run", run), json!({"outcome": "dismissed"}));

    app.eventually("the settings window opening", |app| {
        let windows = app.call("windows", Value::Null);
        window_entry(&windows, "settings")["open"] == true
    });
    app.eventually("the launcher closing", |app| !app.visible());
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn a_key_closes_the_launcher_and_finds_none_afterwards() {
    let app = Instance::start();
    app.show_launcher();

    assert_eq!(
        app.call("key", json!({"key": "escape"})),
        json!({"ok": true})
    );
    app.eventually("the launcher closing", |app| !app.visible());

    let error = app.call_error("key", json!({"key": "escape"}));
    assert_eq!(error["code"], -1, "{error}");
}

// =========================================================
// The console and settings windows
// =========================================================

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn the_console_opens_and_shows_records_while_it_is_enabled() {
    let app = Instance::start_with_settings(json!({"dev_console.enabled": true}));

    assert_eq!(
        app.call("window.open", json!({"id": "console"})),
        json!({"ok": true})
    );

    app.eventually("the console holding records", |app| {
        let snapshot = app.call("window.snapshot", json!({"id": "console"}));
        snapshot["open"] == true && snapshot["total"].as_u64().is_some_and(|total| total > 0)
    });
    let snapshot = app.call("window.snapshot", json!({"id": "console"}));
    assert!(snapshot["shown"].as_u64().is_some_and(|shown| shown > 0));
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn the_console_refuses_to_open_while_it_is_disabled() {
    let app = Instance::start_with_settings(json!({"dev_console.enabled": false}));

    let error = app.call_error("window.open", json!({"id": "console"}));

    assert_eq!(error["code"], -1, "{error}");
    let windows = app.call("windows", Value::Null);
    let console = window_entry(&windows, "devtools");
    assert_eq!(console["open"], false, "{windows}");
    assert_eq!(console["title"], "Developer Tools");
}

#[test]
#[ignore = "starts the app; run through `just test-control`"]
fn the_settings_window_opens_on_the_requested_section() {
    let app = Instance::start();

    assert_eq!(
        app.call(
            "window.open",
            json!({"id": "settings", "params": {"section": "gadgets"}})
        ),
        json!({"ok": true})
    );

    let snapshot = app.call("window.snapshot", json!({"id": "settings"}));
    assert_eq!(snapshot["section"], "gadgets", "{snapshot}");
    assert!(
        snapshot["sections"]
            .as_array()
            .expect("a list")
            .contains(&json!("gadgets")),
        "{snapshot}"
    );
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
    assert_ne!(a["socket_path"], b["socket_path"]);
    assert_ne!(a["data_dir"], b["data_dir"]);

    first.call("show", Value::Null);
    first.eventually("the first launcher showing", Instance::visible);
    assert!(!second.visible(), "a show on one profile reached the other");
    assert_eq!(second.call("status", Value::Null)["shown_count"], 0);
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
fn a_fresh_profile_opens_the_welcome_on_its_first_page() {
    // No `welcome.seen_revision`: a first start. Checks stay off so the
    // instance reaches no network.
    let app = Instance::start_with(json!({"updates.automatic_checks": false}), |_| {});

    app.eventually("the welcome opening", |app| {
        window_entry(&app.call("windows", Value::Null), "welcome")["open"] == true
    });
    let welcome = app.call("window.snapshot", json!({"id": "welcome"}));
    assert_eq!(welcome["page"], 1);
    assert_eq!(welcome["pages"], 4);
    assert_eq!(welcome["heading"], "Welcome to Torchsnap");
    assert_eq!(welcome["can_go_back"], false);
    assert_eq!(welcome["automatic_checks"], false);

    // It cannot be closed before it finished.
    assert_eq!(
        app.call("window.close", json!({"id": "welcome"})),
        json!({"closed": false})
    );
}
