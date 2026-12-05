// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panic hook runs in a subprocess: a panic that reaches the hook
//! cannot be observed from inside the test that causes it. The test
//! binary starts itself, runs `panics_when_asked` there with the report
//! directory in the environment, and reads the files that process left.

use std::path::Path;
use std::process::{Command, Output};

use torchsnap_app::crash;

const DIR_VAR: &str = "TORCHSNAP_CRASH_TEST_DIR";
/// `worker` panics on a named thread only, anything else on the main
/// thread too.
const MODE_VAR: &str = "TORCHSNAP_CRASH_TEST_MODE";

/// The subprocess half. In a normal run the variable is unset and this
/// passes without doing anything.
#[test]
fn panics_when_asked() {
    let Ok(dir) = std::env::var(DIR_VAR) else {
        return;
    };
    crash::install(dir.into());
    let thread = std::thread::Builder::new()
        .name("crash-test-worker".into())
        .spawn(|| panic!("the first line\nthe second line"))
        .expect("the OS starts a thread");
    thread.join().ok();
    if std::env::var(MODE_VAR).is_ok_and(|mode| mode == "worker") {
        return;
    }
    panic!("the main thread panics too");
}

fn run_child(dir: &Path, mode: &str) -> Output {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test starts its own binary once to observe a panic hook"
    )]
    let output = Command::new(std::env::current_exe().expect("a test binary knows its path"))
        .args([
            "--exact",
            "panics_when_asked",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(DIR_VAR, dir)
        .env(MODE_VAR, mode)
        .output()
        .expect("the test binary starts");
    output
}

#[test]
fn a_panic_leaves_a_crash_report_and_still_prints_the_default_message() {
    let dir = tempdir();

    let output = run_child(&dir, "worker");

    let report =
        std::fs::read_to_string(crash::crash_file(&dir)).expect("the hook wrote crash.log");
    assert!(report.starts_with("Torchsnap "), "{report}");
    assert!(report.contains("\nthread: crash-test-worker\n"), "{report}");
    assert!(
        report.contains("\nlocation: crates/torchsnap-app/tests/crash_hook.rs:"),
        "{report}"
    );
    assert!(
        report.contains("\nmessage: the first line\nthe second line\n"),
        "{report}"
    );
    assert!(report.contains("\nbacktrace:\n"), "{report}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("the first line"),
        "the default hook still runs: {stderr}"
    );
}

#[test]
fn the_last_panic_wins_and_the_directory_is_created() {
    let dir = tempdir().join("not-yet-there");

    run_child(&dir, "main");

    let report =
        std::fs::read_to_string(crash::crash_file(&dir)).expect("the hook wrote crash.log");
    assert!(
        report.contains("\nmessage: the main thread panics too\n"),
        "{report}"
    );
    assert!(!report.contains("the first line"), "{report}");
}

fn tempdir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "torchsnap-crash-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("the temp directory is writable");
    dir
}
