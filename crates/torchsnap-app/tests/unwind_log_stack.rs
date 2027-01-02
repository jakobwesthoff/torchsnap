// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The stack of a record that a `Drop` writes while a panic unwinds. A
//! capture taken in such a `Drop` has none of the panic runtime's frames
//! (`panic_with_hook`, `rust_begin_unwind`, `panic_fmt`): it starts at the
//! logging code and the frames below it are those of the scopes that own the
//! guard. Observed on macOS aarch64, so the file runs there only. The test
//! lives outside the crate so that the logging code sits in a different file
//! than the code under test, as it does in the app. The process holds one
//! test: the log file is attached once per process.
#![cfg(target_os = "macos")]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use torchsnap_app::logging::log::{attach_file, file_stack, init, mirror_records};
use torchsnap_base::console::{Collector, Level, Stack};

/// Runs its closure when it drops, which is what a guard does on the way out
/// of a panicking scope.
struct OnDrop<F: Fn()>(F);

impl<F: Fn()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// The scope that panics with a guard pending. The frames are kept apart
/// (`inline(never)`) so that the stacks can name them.
#[inline(never)]
fn panicking_scope(cleanup: &dyn Fn()) {
    let _guard = OnDrop(cleanup);
    panic!("a panic that a guard unwinds through");
}

/// The caller of the panicking scope, one frame above `catch_unwind`.
#[inline(never)]
fn owner(cleanup: &dyn Fn()) {
    panicking_scope(cleanup);
}

/// Runs `cleanup` in a guard that a panic two calls below `catch_unwind`
/// unwinds, with the panic hook silenced for the duration so that nothing
/// prints. The hook is back in place before the caller asserts anything.
#[inline(never)]
fn unwind_through(cleanup: impl Fn()) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = catch_unwind(AssertUnwindSafe(|| owner(&cleanup)));
    std::panic::set_hook(hook);
    assert!(outcome.is_err(), "the panic unwinds to the catch");
}

/// The direct capture that its stack must start at.
#[inline(never)]
fn capture_from_drop() -> String {
    Stack::capture_unbudgeted().text()
}

/// The logging code that the stacks must start at.
#[inline(never)]
fn log_from_drop() {
    log::error!("a record of the log macros in a drop");
}

/// The logging code of the second writer.
#[inline(never)]
fn console_log_from_drop(log: &torchsnap_base::console::Log) {
    log.write(
        Level::Error,
        "test.unwind",
        "a record of the console in a drop",
        Vec::new(),
        None,
    );
}

/// The frames of the `stack=` field of the file line that carries
/// `message`, top first.
fn frames_of(text: &str, message: &str) -> Vec<String> {
    let line = text
        .lines()
        .find(|line| line.contains(message))
        .unwrap_or_else(|| panic!("a line for {message}: {text}"));
    let (_, stack) = line.rsplit_once(" stack=").expect("a line with a stack");
    stack.split(" | ").map(str::to_owned).collect()
}

/// Position of the first frame that carries `name`.
fn index_of(frames: &[String], name: &str, what: &str) -> usize {
    frames
        .iter()
        .position(|frame| frame.contains(name))
        .unwrap_or_else(|| panic!("{what}: no frame {name}: {frames:?}"))
}

/// What a trimmed stack of a guard during unwinding shows: it starts at the
/// logging code, and the scope that held the guard, its caller and the
/// function that caught the panic follow in that order. A stack that began at the panic's site or
/// lower would not start at `logging_fn`.
fn assert_unwinding_stack(frames: &[String], logging_fn: &str, what: &str) {
    assert!(
        frames[0].contains(logging_fn),
        "{what}: the stack starts at {logging_fn}: {frames:?}"
    );
    let scope = index_of(frames, "panicking_scope", what);
    let owner = index_of(frames, "owner", what);
    let catcher = index_of(frames, "unwind_through", what);
    assert!(
        scope < owner && owner < catcher,
        "{what}: scope, owner and catcher follow in order: {frames:?}"
    );
}

#[test]
fn a_record_written_by_a_drop_during_unwinding_starts_at_the_drop() {
    // A raw capture first, before any trimming could hide a frame. It is
    // taken directly: the stacks of the two log paths exist only trimmed.
    // The capture and the resolution share a lock in std, and nothing else
    // resolves yet.
    let raw = Mutex::new(String::new());
    unwind_through(|| {
        *raw.lock().expect("no other holder") = capture_from_drop();
    });
    let raw = raw.into_inner().expect("no other holder");
    for gone in ["panic_with_hook", "rust_begin_unwind", "panic_fmt"] {
        assert!(
            !raw.contains(gone),
            "the raw stack has the panic's frame {gone}: {raw}"
        );
    }
    let trimmed: Vec<String> = file_stack(&raw).split(" | ").map(str::to_owned).collect();
    assert!(
        trimmed[0].contains("capture_from_drop"),
        "a direct capture starts at its capturing function: {trimmed:?}"
    );
    let scope = index_of(&trimmed, "panicking_scope", "a direct capture");
    let catcher = index_of(&trimmed, "unwind_through", "a direct capture");
    assert!(scope < catcher, "{trimmed:?}");

    let dir = tempfile::tempdir().expect("a temp dir");
    init();
    attach_file(dir.path());
    let collector = Collector::new(false);
    mirror_records(&collector);
    let log = collector.log();

    unwind_through(log_from_drop);
    // The file's writer resolves the stack of the first record, and a
    // capture declines while any thread resolves: the second record waits
    // for the writer to finish.
    log::logger().flush();
    unwind_through(|| console_log_from_drop(&log));
    log::logger().flush();

    let text = std::fs::read_to_string(dir.path().join("torchsnap.log")).expect("the file");
    assert_unwinding_stack(
        &frames_of(&text, "a record of the log macros in a drop"),
        "log_from_drop",
        "the log macros",
    );
    assert_unwinding_stack(
        &frames_of(&text, "a record of the console in a drop"),
        "console_log_from_drop",
        "console::Log",
    );
}
