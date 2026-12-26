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
///
/// The body runs on the thread `panics_when_asked`, which libtest starts,
/// not on `main`. The hook knows that name as an unknown thread, so a
/// panic there is a crash.
#[test]
fn panics_when_asked() {
    let Ok(dir) = std::env::var(DIR_VAR) else {
        return;
    };
    let mode = std::env::var(MODE_VAR).unwrap_or_default();
    without_core_dumps();
    // A panic during another panic's unwinding makes std's default hook
    // print a resolved backtrace of its own, and these modes' tests read
    // the report, not stderr. A silent hook takes its place, and the crash
    // hook calls that one as the hook before it.
    if matches!(mode.as_str(), "nested" | "runtime-double") {
        std::panic::set_hook(Box::new(|_| {}));
    }
    // Only `worker` reads the frames of its report. Resolving them takes
    // about half a second in a test binary of this size, so the other
    // modes write their reports without.
    if mode == "worker" {
        crash::install(dir.clone().into());
    } else {
        crash::install_without_frames(dir.clone().into());
    }
    match mode.as_str() {
        "runtime" => on_thread("torchsnap-core", "recovered on a runtime thread"),
        "default-runtime" => on_thread("torchsnap-default-runtime", "recovered on the default"),
        "scope" => in_scope("recovered in a scope"),
        "scope-with-file" => {
            torchsnap_app::log::init();
            torchsnap_app::log::attach_file(Path::new(&dir));
            in_scope("recovered in a scope");
            // The hook captured the stack once and logged the panic with
            // it: the logger must not capture a second one. A failed
            // assertion is a crash, which the parent test looks for.
            assert_eq!(torchsnap_base::console::Stack::captured_by_this_thread(), 1);
            // A recovered panic is not worth a cold symbol resolution on the
            // thread that panicked: the log file's writer thread resolves it.
            assert_eq!(torchsnap_base::console::Stack::resolved_by_this_thread(), 0);
            log::logger().flush();
        }
        "recovered-only" => {
            in_scope("recovered in a scope");
            on_thread("torchsnap-core", "recovered on a runtime thread");
        }
        "runtime-double" => {
            // A destructor that panics while a task's panic unwinds ends the
            // process, whatever tokio would have caught. The runtime thread
            // is known by name, so only the scope can tell.
            struct Bomb;
            impl Drop for Bomb {
                fn drop(&mut self) {
                    panic!("p2 from a task's destructor");
                }
            }
            let task = torchsnap_base::runtime::spawn(async {
                let _bomb = Bomb;
                panic!("p1 in a task");
            });
            // The process aborts while this waits.
            #[expect(
                clippy::disallowed_methods,
                reason = "the child waits for its task until the process aborts"
            )]
            let result = torchsnap_base::runtime::block_on(task);
            torchsnap_base::best_effort::discard(
                result,
                "the process ends before the task's result exists",
            );
        }
        "in-backtrace" => {
            // A panic raised inside std's backtrace code: the hook must not
            // capture a backtrace of its own there.
            let _inside = torchsnap_base::panics::BacktraceGuard::enter();
            panic!("inside backtrace code");
        }
        "crash-first" => {
            let outcome = std::panic::catch_unwind(|| panic!("the first crash"));
            assert!(outcome.is_err());
        }
        "root-cause" => {
            on_thread("torchsnap-core", "the root cause");
            panic!("the final crash");
        }
        "nested" => {
            // A destructor that panics while the first panic unwinds ends
            // the process, so this mode never returns.
            struct Bomb;
            impl Drop for Bomb {
                fn drop(&mut self) {
                    panic!("p2 from a destructor");
                }
            }
            torchsnap_base::best_effort::discard(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    torchsnap_base::panics::recovering(|| {
                        let _bomb = Bomb;
                        panic!("p1 recovered");
                    })
                })),
                "the process ends before this result exists",
            );
        }
        _ => {
            on_thread("crash-test-worker", "the first line\nthe second line");
            if mode != "worker" {
                panic!("the main thread panics too");
            }
        }
    }
}

/// The modes with a panic in a destructor abort the process, and an
/// aborted debug binary of this size leaves a core dump of about 26 MB
/// where the system keeps them (systemd-coredump on Linux), which took
/// over a second per child. The tests read the crash report, never a
/// core, so the child allows none.
fn without_core_dumps() {
    #[cfg(unix)]
    {
        let none = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: `none` is a valid `rlimit` that `setrlimit` only reads,
        // and the limit is this process's own.
        assert_eq!(
            unsafe { libc::setrlimit(libc::RLIMIT_CORE, &none) },
            0,
            "the core limit"
        );
    }
}

/// A panic on a thread of this name that nobody catches inside the thread:
/// the join result is the only trace.
fn on_thread(name: &str, message: &'static str) {
    let thread = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || panic!("{message}"))
        .expect("the OS starts a thread");
    torchsnap_base::best_effort::discard(thread.join(), "test cleanup");
}

/// A panic that code catches inside a recovery scope, the way the settings
/// dispatcher does.
fn in_scope(message: &'static str) {
    let outcome =
        std::panic::catch_unwind(|| torchsnap_base::panics::recovering(|| panic!("{message}")));
    assert!(outcome.is_err());
}

fn run_child(dir: &Path, mode: &str) -> Output {
    run_child_with(dir, mode, &[])
}

/// [`run_child`] with `variables` set in the child's environment.
fn run_child_with(dir: &Path, mode: &str, variables: &[(&str, &str)]) -> Output {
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
        .envs(variables.iter().copied())
        .output()
        .expect("the test binary starts");
    output
}

#[test]
fn a_panic_leaves_a_crash_report_and_still_prints_the_default_message() {
    let scratch = tempfile::tempdir().expect("the temp directory is writable");
    let dir = scratch.path();

    let output = run_child(dir, "worker");

    let report = std::fs::read_to_string(crash::crash_file(dir)).expect("the hook wrote crash.log");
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
    let (_, frames) = report.split_once("\nbacktrace:\n").expect("a backtrace");
    assert!(
        frames.contains("on_thread"),
        "the backtrace names the function that panicked: {frames}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("the first line"),
        "the default hook still runs: {stderr}"
    );
}

/// The console reads the `time:` line back, also in a report an older
/// release wrote, so its form is fixed: local time to the second with a
/// numeric offset, `+00:00` in UTC.
#[test]
fn a_crash_report_names_the_local_time_to_the_second_with_its_offset() {
    for (zone, offset) in [
        ("UTC", "+00:00"),
        ("Asia/Kathmandu", "+05:45"),
        ("America/Phoenix", "-07:00"),
    ] {
        let scratch = tempfile::tempdir().expect("the temp directory is writable");
        run_child_with(scratch.path(), "worker", &[("TZ", zone)]);

        let report = std::fs::read_to_string(crash::crash_file(scratch.path()))
            .expect("the hook wrote crash.log");
        let time = report
            .lines()
            .find_map(|line| line.strip_prefix("time: "))
            .expect("the report names a time");
        let shape: String = time
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        assert!(
            shape == "0000-00-00T00:00:00+00:00" || shape == "0000-00-00T00:00:00-00:00",
            "{zone}: {time}"
        );
        assert!(time.ends_with(offset), "{zone}: {time}");
    }
}

#[test]
fn the_last_panic_wins_and_the_directory_is_created() {
    let scratch = tempfile::tempdir().expect("the temp directory is writable");
    let dir = scratch.path().join("not-yet-there");

    run_child(&dir, "main");

    let report =
        std::fs::read_to_string(crash::crash_file(&dir)).expect("the hook wrote crash.log");
    assert!(
        report.contains("\nmessage: the main thread panics too\n"),
        "{report}"
    );
    let (current, earlier) = report
        .split_once("\npanics before this one:\n")
        .unwrap_or((&report, ""));
    assert!(!current.contains("the first line"), "{report}");
    assert!(earlier.contains("the first line"), "{report}");
}

fn recovered_dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("the temp directory is writable")
}

#[test]
fn a_panic_on_a_runtime_thread_writes_no_crash_log() {
    for mode in ["runtime", "default-runtime"] {
        let scratch = recovered_dir();
        let output = run_child(scratch.path(), mode);

        assert!(
            !crash::crash_file(scratch.path()).exists(),
            "{mode}: a panic that tokio catches is not a crash"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("recovered on"), "{mode}: {stderr}");
    }
}

#[test]
fn a_panic_inside_a_recovery_scope_writes_no_crash_log() {
    let scratch = recovered_dir();

    run_child(scratch.path(), "scope");

    assert!(!crash::crash_file(scratch.path()).exists());
}

#[test]
fn a_later_recovered_panic_leaves_the_previous_crash_log_untouched() {
    let scratch = recovered_dir();
    run_child(scratch.path(), "crash-first");
    let before = std::fs::read(crash::crash_file(scratch.path())).expect("run 1 wrote crash.log");
    assert!(String::from_utf8_lossy(&before).contains("message: the first crash"));

    run_child(scratch.path(), "recovered-only");

    let after = std::fs::read(crash::crash_file(scratch.path())).expect("crash.log stays");
    assert_eq!(after, before);
}

#[test]
fn a_crash_after_a_recovered_panic_names_the_recovered_one() {
    let scratch = recovered_dir();

    run_child(scratch.path(), "root-cause");

    let report =
        std::fs::read_to_string(crash::crash_file(scratch.path())).expect("the hook wrote it");
    assert!(report.contains("\nmessage: the final crash\n"), "{report}");
    let (_, earlier) = report
        .split_once("\npanics before this one:\n")
        .unwrap_or_else(|| panic!("no section of earlier panics: {report}"));
    assert!(earlier.contains("recovered"), "{earlier}");
    assert!(earlier.contains("the root cause"), "{earlier}");
    assert!(earlier.contains("torchsnap-core"), "{earlier}");
}

#[test]
fn a_destructor_that_panics_during_a_recovered_panic_is_a_crash_with_both_messages() {
    let scratch = recovered_dir();

    run_child(scratch.path(), "nested");

    let report = std::fs::read_to_string(crash::crash_file(scratch.path()))
        .expect("a panic during unwinding ends the process and is a crash");
    // Rust raises a third panic, "panic in a destructor during cleanup",
    // and the hook writes its report over the one of the destructor's
    // panic. The earlier panics keep both messages.
    let (_, earlier) = report
        .split_once("\npanics before this one:\n")
        .unwrap_or_else(|| panic!("no section of earlier panics: {report}"));
    assert!(earlier.contains("crash thread"), "{earlier}");
    assert!(earlier.contains("p2 from a destructor"), "{earlier}");
    assert!(earlier.contains("recovered thread"), "{earlier}");
    assert!(earlier.contains("p1 recovered"), "{earlier}");
}

#[test]
fn a_recovered_panic_leaves_exactly_one_log_line_with_its_stack() {
    let scratch = recovered_dir();

    run_child(scratch.path(), "scope-with-file");

    assert!(
        !crash::crash_file(scratch.path()).exists(),
        "the child's own checks failed: one capture per panic, no resolution on the panicking thread"
    );

    let log = std::fs::read_to_string(scratch.path().join("torchsnap.log"))
        .expect("the error reaches the log file");
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.contains("panic: recovered in a scope"))
        .collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0].contains(" ERROR "), "{}", lines[0]);
    assert!(lines[0].contains(" stack="), "{}", lines[0]);
    let (_, stack) = lines[0].rsplit_once(" stack=").expect("a stack");
    let first = stack.split(" | ").next().expect("a frame");
    // ThinLTO promotes the panicking closure to a symbol with a `.llvm.<hash>`
    // suffix, which the object-file lookup misses without a dSYM, so the
    // frame is identified by its symbol. With a dSYM it shows the file.
    assert!(
        first.contains("crash_hook::in_scope") || first.contains("tests/crash_hook.rs"),
        "the stack starts at the panicking code, not in the hook: {stack}"
    );
    assert!(
        lines[0].contains("in_scope"),
        "the stack names the panicking function: {}",
        lines[0]
    );
}

/// Runs the child like `run_child`, and gives up on it after `limit`: a hook
/// that waits for a lock its own thread holds never exits.
fn run_child_bounded(dir: &Path, mode: &str, limit: std::time::Duration) -> String {
    use std::io::Read as _;
    use std::process::Stdio;

    #[expect(
        clippy::disallowed_methods,
        reason = "the test starts its own binary once to observe a panic hook"
    )]
    let mut child = Command::new(std::env::current_exe().expect("a test binary knows its path"))
        .args([
            "--exact",
            "panics_when_asked",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(DIR_VAR, dir)
        .env(MODE_VAR, mode)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the test binary starts");
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        torchsnap_base::best_effort::discard(
            stderr.read_to_string(&mut text),
            "a child that dies badly leaves whatever it wrote",
        );
        torchsnap_base::best_effort::discard(done.send(text), "the test may have given up");
    });
    // The pipe closes when the child exits, so the text arrives then.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test waits for its child for at most `limit`"
    )]
    let received = finished.recv_timeout(limit);
    let Ok(text) = received else {
        torchsnap_base::best_effort::discard(child.kill(), "the child may have just exited");
        panic!("the child did not exit within {limit:?}");
    };
    torchsnap_base::best_effort::discard(child.wait(), "the exit status does not matter");
    text
}

/// A panic raised inside std's backtrace code holds std's backtrace lock,
/// and std's default hook takes the same lock. User code cannot raise such
/// a panic for real: std's lock is private and resolution calls no
/// user code. So the test sets the flag the hook asks (`in_backtrace`) and
/// checks what the hook must then do: not call the default hook, print its
/// own line, still write the report and exit.
#[test]
fn a_panic_inside_backtrace_code_skips_the_default_hook_and_still_exits() {
    let scratch = recovered_dir();

    let stderr = run_child_bounded(
        scratch.path(),
        "in-backtrace",
        std::time::Duration::from_secs(30),
    );

    assert!(
        !stderr.contains("panicked at"),
        "the default hook ran: {stderr}"
    );
    assert!(
        stderr.contains("panic inside backtrace code: inside backtrace code"),
        "the hook prints its own line: {stderr}"
    );
    let report = std::fs::read_to_string(crash::crash_file(scratch.path()))
        .expect("the hook wrote crash.log");
    assert!(
        report.contains("backtrace:\nunavailable (panic inside backtrace code)\n"),
        "{report}"
    );
}

#[test]
fn a_panic_inside_backtrace_code_still_writes_a_report_without_capturing() {
    let scratch = recovered_dir();

    run_child(scratch.path(), "in-backtrace");

    let report = std::fs::read_to_string(crash::crash_file(scratch.path()))
        .expect("the hook wrote crash.log");
    assert!(
        report.contains("\nmessage: inside backtrace code\n"),
        "{report}"
    );
    assert!(
        report.contains("backtrace:\nunavailable (panic inside backtrace code)\n"),
        "{report}"
    );
}

#[test]
fn a_destructor_that_panics_in_a_runtime_task_is_a_crash() {
    let scratch = recovered_dir();

    run_child(scratch.path(), "runtime-double");

    let report = std::fs::read_to_string(crash::crash_file(scratch.path()))
        .expect("a panic during unwinding ends the process, so it is a crash");
    // The abort follows a third panic, "panic in a destructor during
    // cleanup", whose report replaces the destructor's; both earlier
    // messages are listed.
    assert!(report.contains("p2 from a task's destructor"), "{report}");
    assert!(report.contains("p1 in a task"), "{report}");
}
