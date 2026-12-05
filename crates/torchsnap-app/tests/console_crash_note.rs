// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The console's note about a crash, end to end: a subprocess panics
//! with the real hook installed, and the console of the next run shows
//! one `app.crash` row, writes `crash.seen`, and shows nothing the
//! second time. While the console setting is off the note waits and no
//! marker is written (O20).

use std::path::{Path, PathBuf};
use std::process::Command;

use futures::executor::block_on;
use torchsnap_app::adapters::console::CoreConsole;
use torchsnap_app::crash;
use torchsnap_app::ports::console::ConsolePort;
use torchsnap_core::console::Collector;

const DIR_VAR: &str = "TORCHSNAP_CONSOLE_NOTE_DIR";

/// The subprocess half. In a normal run the variable is unset and this
/// passes without doing anything.
#[test]
fn panics_when_asked() {
    let Ok(dir) = std::env::var(DIR_VAR) else {
        return;
    };
    crash::install(dir.into());
    panic!("index out of bounds\nsecond line");
}

fn crash_in(dir: &Path) {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test starts its own binary once to leave a crash report"
    )]
    let status = Command::new(std::env::current_exe().expect("a test binary knows its path"))
        .args(["--exact", "panics_when_asked", "--test-threads=1"])
        .env(DIR_VAR, dir)
        .output()
        .expect("the test binary starts");
    assert!(crash::crash_file(dir).exists(), "{status:?}");
}

fn tempdir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "torchsnap-console-note-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("the temp directory is writable");
    dir
}

fn crash_rows(collector: &Collector) -> usize {
    collector
        .records()
        .iter()
        .filter(|record| record.target == "app.crash")
        .count()
}

#[test]
fn the_next_console_shows_the_crash_once_and_marks_it_seen() {
    let dir = tempdir();
    crash_in(&dir);

    let first = CoreConsole::new(Collector::new(true), dir.clone());
    let note = block_on(first.take_crash_note()).expect("an unseen crash");
    assert_eq!(crash_rows(first.collector()), 1);
    block_on(first.mark_crash_seen(note));
    assert!(dir.join("crash.seen").exists());

    let second = CoreConsole::new(Collector::new(true), dir);
    assert_eq!(block_on(second.take_crash_note()), None);
    assert_eq!(crash_rows(second.collector()), 0);
}

#[test]
fn with_the_console_off_the_note_waits_and_no_marker_is_written() {
    let dir = tempdir();
    crash_in(&dir);

    let off = CoreConsole::new(Collector::new(false), dir.clone());
    assert_eq!(block_on(off.take_crash_note()), None);
    assert!(!dir.join("crash.seen").exists());
}
