// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;

use super::*;

/// A program that records what `open(1)` would have received: one
/// argument per line in `<script>.args`, and `<script>.stdin` holding
/// `null` when its standard input is `/dev/null`.
struct Recorder {
    dir: tempfile::TempDir,
}

impl Recorder {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let script = dir.path().join("open");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
                 for argument in \"$@\"; do printf '%s\\n' \"$argument\"; done > \"$0.args\"\n\
                 if [ /dev/stdin -ef /dev/null ]; then echo null; else echo inherited; fi > \"$0.stdin\"\n",
        )
        .expect("the script is written");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("the script is executable");
        Self { dir }
    }

    fn program(&self) -> String {
        self.dir
            .path()
            .join("open")
            .to_str()
            .expect("utf-8 path")
            .to_owned()
    }

    fn arguments(&self) -> Vec<Vec<u8>> {
        let bytes = std::fs::read(self.dir.path().join("open.args")).expect("the script ran");
        bytes
            .strip_suffix(b"\n")
            .expect("every argument ends in a newline")
            .split(|byte| *byte == b'\n')
            .map(<[u8]>::to_vec)
            .collect()
    }

    /// Whether the program ran at all.
    fn ran(&self) -> bool {
        self.dir.path().join("open.args").exists()
    }

    fn stdin(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("open.stdin"))
            .expect("the script ran")
            .trim()
            .to_owned()
    }
}

#[test]
fn a_missing_open_program_is_reported_as_could_not_start_open() {
    let error = open_with("torchsnap-no-such-program", &[], &OpenLimit::none())
        .expect_err("no such program");

    assert_eq!(
        format!("{error:#}"),
        "could not start open: No such file or directory (os error 2)"
    );
}

#[test]
fn the_open_program_is_the_system_tool_by_absolute_path() {
    assert_eq!(OPEN_PROGRAM, "/usr/bin/open");
}

#[test]
fn a_url_that_looks_like_an_option_follows_the_end_of_options_marker() {
    let recorder = Recorder::new();

    open_url_via(&recorder.program(), "-aTerminal", &OpenLimit::none()).expect("the stub succeeds");

    assert_eq!(
        recorder.arguments(),
        [b"--".to_vec(), b"-aTerminal".to_vec()]
    );
}

#[test]
fn a_path_that_looks_like_an_option_follows_the_end_of_options_marker() {
    let recorder = Recorder::new();

    open_path_via(
        &recorder.program(),
        Path::new("-bcom.apple.Terminal"),
        &OpenLimit::none(),
    )
    .expect("the stub succeeds");

    assert_eq!(
        recorder.arguments(),
        [b"--".to_vec(), b"-bcom.apple.Terminal".to_vec()]
    );
}

#[test]
fn revealing_a_path_keeps_its_option_before_the_end_of_options_marker() {
    let recorder = Recorder::new();

    reveal_path_via(
        &recorder.program(),
        Path::new("-bcom.apple.Terminal"),
        &OpenLimit::none(),
    )
    .expect("the stub succeeds");

    assert_eq!(
        recorder.arguments(),
        [
            b"-R".to_vec(),
            b"--".to_vec(),
            b"-bcom.apple.Terminal".to_vec()
        ]
    );
}

#[test]
fn a_path_that_is_no_utf8_text_reaches_the_program_byte_for_byte() {
    let recorder = Recorder::new();
    let path = Path::new(OsStr::from_bytes(b"/tmp/caf\xe9-\xff"));

    open_path_via(&recorder.program(), path, &OpenLimit::none()).expect("the stub succeeds");

    assert_eq!(
        recorder.arguments(),
        [b"--".to_vec(), b"/tmp/caf\xe9-\xff".to_vec()]
    );
}

// Red only where the test runner's own standard input is not
// `/dev/null`; run it with `< Cargo.toml` to see it fail.
#[test]
fn the_program_reads_no_standard_input() {
    let recorder = Recorder::new();

    open_url_via(
        &recorder.program(),
        "https://example.org",
        &OpenLimit::none(),
    )
    .expect("the stub succeeds");

    assert_eq!(recorder.stdin(), "null");
}

fn failure_text(error: PlatformError) -> String {
    error.into_cause().to_string()
}

// The real `/usr/bin/open` answers an argument after `--` that names no
// file with a failure and opens nothing.
#[test]
fn the_trait_methods_run_the_system_open_and_report_its_exit_status() {
    let missing = Path::new("/nonexistent/torchsnap-opener-test");

    for error in [
        MacOpener.open_path(missing, &OpenLimit::none()),
        MacOpener.reveal_path(missing, &OpenLimit::none()),
        MacOpener.open_url("-aTorchsnapNoSuchApplication", &OpenLimit::none()),
    ] {
        let text = failure_text(error.expect_err("nothing is opened"));
        assert!(text.starts_with("open exited with "), "{text}");
    }
}

// =========================================================
// The limit of an open
//
// A stand-in for open(1) that never exits on its own shows
// whether the wait ends and the process with it. The tests
// learn both from a FIFO the stand-in holds open, so no test
// sleeps.
// =========================================================

/// How long a test waits for anything before it fails. Every wait ends
/// far sooner when the code works.
const GUARD_TIMEOUT: Duration = Duration::from_secs(10);

/// What the reader of the stand-in's FIFO saw.
#[derive(Debug, PartialEq, Eq)]
enum Stage {
    /// The stand-in opened its end of the FIFO, so it runs.
    Started,
    /// The FIFO reached its end: the kernel closed the stand-in's end
    /// because the process ended.
    Ended,
}

/// A program that writes its pid to `<script>.pid`, opens the FIFO
/// `<script>.alive` for writing, which waits until the test reads it,
/// and then waits to open the FIFO `<script>.never`, which nobody
/// writes. It ends only when it is killed.
struct Blocker {
    dir: tempfile::TempDir,
}

impl Blocker {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let script = dir.path().join("open");
        for fifo in ["open.alive", "open.never"] {
            let path = std::ffi::CString::new(dir.path().join(fifo).as_os_str().as_bytes())
                .expect("the temp path has no NUL");
            // SAFETY: `path` is a valid NUL-terminated string.
            let made = unsafe { libc::mkfifo(path.as_ptr(), 0o600) };
            assert_eq!(
                made,
                0,
                "mkfifo {fifo}: {}",
                std::io::Error::last_os_error()
            );
        }
        std::fs::write(
            &script,
            "#!/bin/sh\n\
                 echo $$ > \"$0.pid\"\n\
                 exec 3>\"$0.alive\"\n\
                 exec 4<\"$0.never\"\n",
        )
        .expect("the script is written");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("the script is executable");
        Self { dir }
    }

    fn program(&self) -> String {
        self.dir
            .path()
            .join("open")
            .to_str()
            .expect("utf-8 path")
            .to_owned()
    }

    /// Reads the stand-in's FIFO on a thread of its own and reports
    /// each stage of the stand-in's life.
    fn watch(&self) -> mpsc::Receiver<Stage> {
        let alive = self.dir.path().join("open.alive");
        let (stages, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            // Opening a FIFO for reading waits for its writer.
            let mut fifo = std::fs::File::open(&alive).expect("the FIFO opens");
            report(&stages, Stage::Started);
            let mut rest = Vec::new();
            if std::io::Read::read_to_end(&mut fifo, &mut rest).is_ok() {
                report(&stages, Stage::Ended);
            }
        });
        receiver
    }

    /// Whether the stand-in started at all.
    fn ran(&self) -> bool {
        self.dir.path().join("open.pid").exists()
    }

    /// Kills the stand-in and releases the reader of its FIFO, so a
    /// failing test leaves no process or thread behind.
    fn kill(&self) {
        let pid = std::fs::read_to_string(self.dir.path().join("open.pid"))
            .ok()
            .and_then(|text| text.trim().parse::<libc::pid_t>().ok());
        if let Some(pid) = pid {
            // SAFETY: SIGKILL to the stand-in's pid; at worst it has
            // already ended and the call fails.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        self.release_reader();
    }

    /// Opens the writing end of the stand-in's FIFO for a moment. A
    /// reader that still waits for a writer goes on, and it sees the end
    /// of the FIFO once no stand-in holds it open.
    fn release_reader(&self) {
        use std::os::unix::fs::OpenOptionsExt as _;
        let opened = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(self.dir.path().join("open.alive"));
        // Without a reader the open fails, and nothing waits.
        if let Err(error) = opened {
            log::debug!("no reader waits on the FIFO: {error}");
        }
    }
}

/// Sends `value` to the test. A failed send means the test has already
/// failed and stopped listening.
fn report<T>(sender: &mpsc::Sender<T>, value: T) {
    if sender.send(value).is_err() {
        log::debug!("the test no longer listens");
    }
}

/// The next message on `receiver`, or a failure that names `what`
/// after `GUARD_TIMEOUT`, killing the stand-in first.
#[expect(
    clippy::disallowed_methods,
    reason = "a test thread waits for another thread's report, bounded by a guard"
)]
fn within<T>(receiver: &mpsc::Receiver<T>, blocker: &Blocker, what: &str) -> T {
    receiver.recv_timeout(GUARD_TIMEOUT).unwrap_or_else(|_| {
        blocker.kill();
        panic!("{what} did not happen within {GUARD_TIMEOUT:?}")
    })
}

/// Runs an open of the stand-in under `limit` on a thread of its own.
fn open_on_a_thread(blocker: &Blocker, limit: OpenLimit) -> mpsc::Receiver<anyhow::Result<()>> {
    let program = blocker.program();
    let (result, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        report(
            &result,
            open_url_via(&program, "https://example.org", &limit),
        );
    });
    receiver
}

#[test]
fn a_cancelled_open_kills_open_and_returns_an_error() {
    let blocker = Blocker::new();
    let stages = blocker.watch();
    let cancel = Arc::new(AtomicBool::new(false));
    let result = open_on_a_thread(
        &blocker,
        OpenLimit {
            deadline: None,
            cancel: Some(Arc::clone(&cancel)),
        },
    );
    assert_eq!(
        within(&stages, &blocker, "the start of open"),
        Stage::Started
    );

    cancel.store(true, Ordering::SeqCst);

    let error = within(&result, &blocker, "the end of the cancelled open")
        .expect_err("a cancelled open fails");
    assert_eq!(format!("{error:#}"), "open was cancelled and stopped");
    assert_eq!(within(&stages, &blocker, "the end of open"), Stage::Ended);
}

/// Timing: run it several times when the wait changes. A loaded machine
/// may reach the deadline before the thread starts open(1), or before
/// the stand-in opens its FIFO; both still end with nothing running.
#[test]
fn an_open_past_its_deadline_kills_open_and_returns_an_error() {
    let blocker = Blocker::new();
    let stages = blocker.watch();
    let started = Instant::now();
    let limit = Duration::from_millis(300);
    let result = open_on_a_thread(
        &blocker,
        OpenLimit {
            deadline: Some(started + limit),
            cancel: None,
        },
    );

    let error = within(&result, &blocker, "the end of the open past its deadline")
        .expect_err("an open past its deadline fails");

    assert!(
        started.elapsed() >= limit,
        "ended after {:?}",
        started.elapsed()
    );
    match format!("{error:#}").as_str() {
        "open did not finish in time and was stopped" => {}
        "open had no time left and did not start" => {
            assert!(!blocker.ran(), "a stand-in ran without time left");
        }
        other => panic!("unexpected error: {other}"),
    }
    // The reader goes on whether or not the stand-in reached its FIFO,
    // and the FIFO ends only when no stand-in holds it open.
    blocker.release_reader();
    assert_eq!(
        within(&stages, &blocker, "the start of open"),
        Stage::Started
    );
    assert_eq!(within(&stages, &blocker, "the end of open"), Stage::Ended);
}

/// A program that writes its pid to `<script>.pid` and its process
/// group to `<script>.pgid`.
struct GroupReporter {
    dir: tempfile::TempDir,
}

impl GroupReporter {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let script = dir.path().join("open");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
                 echo $$ > \"$0.pid\"\n\
                 /bin/ps -o pgid= -p $$ > \"$0.pgid\"\n",
        )
        .expect("the script is written");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("the script is executable");
        Self { dir }
    }

    fn program(&self) -> String {
        self.dir
            .path()
            .join("open")
            .to_str()
            .expect("utf-8 path")
            .to_owned()
    }

    /// The program's pid and its process group.
    fn ids(&self) -> (String, String) {
        let read = |name: &str| {
            std::fs::read_to_string(self.dir.path().join(name))
                .expect("the program ran")
                .trim()
                .to_owned()
        };
        (read("open.pid"), read("open.pgid"))
    }
}

/// An open without a limit is never ended by the host, so it stays in
/// the caller's process group, like any program the app starts.
#[test]
fn an_open_without_a_limit_stays_in_the_callers_process_group() {
    let reporter = GroupReporter::new();

    open_url_via(
        &reporter.program(),
        "https://example.org",
        &OpenLimit::none(),
    )
    .expect("the program succeeds");

    let (pid, group) = reporter.ids();
    assert_ne!(group, pid, "the open got a process group of its own");
}

#[test]
fn an_open_with_a_limit_gets_a_process_group_of_its_own() {
    let reporter = GroupReporter::new();
    let limit = OpenLimit {
        deadline: Some(Instant::now() + GUARD_TIMEOUT),
        cancel: None,
    };

    open_url_via(&reporter.program(), "https://example.org", &limit).expect("the program succeeds");

    let (pid, group) = reporter.ids();
    assert_eq!(group, pid, "the open shares the caller's process group");
}

#[test]
fn an_open_cancelled_before_it_starts_runs_nothing() {
    let recorder = Recorder::new();
    let limit = OpenLimit {
        deadline: None,
        cancel: Some(Arc::new(AtomicBool::new(true))),
    };

    let error = open_url_via(&recorder.program(), "https://example.org", &limit)
        .expect_err("a cancelled open fails");

    assert_eq!(format!("{error:#}"), "open was cancelled before it started");
    assert!(!recorder.ran(), "the program ran");
}

#[test]
fn an_open_whose_deadline_has_passed_runs_nothing() {
    let recorder = Recorder::new();
    let limit = OpenLimit {
        deadline: Some(Instant::now()),
        cancel: None,
    };

    let error = open_url_via(&recorder.program(), "https://example.org", &limit)
        .expect_err("an open without time fails");

    assert_eq!(
        format!("{error:#}"),
        "open had no time left and did not start"
    );
    assert!(!recorder.ran(), "the program ran");
}

/// The limits under which a program that exits at once is judged by its
/// exit status alone.
fn limits_with_time_to_spare() -> [OpenLimit; 2] {
    [
        OpenLimit {
            deadline: Some(Instant::now() + GUARD_TIMEOUT),
            cancel: Some(Arc::new(AtomicBool::new(false))),
        },
        OpenLimit {
            deadline: None,
            cancel: Some(Arc::new(AtomicBool::new(false))),
        },
    ]
}

#[test]
fn an_open_that_exits_within_its_limit_succeeds() {
    for limit in limits_with_time_to_spare() {
        let recorder = Recorder::new();

        open_url_via(&recorder.program(), "https://example.org", &limit)
            .unwrap_or_else(|error| panic!("{limit:?}: {error:#}"));

        assert!(recorder.ran(), "{limit:?}: the program did not run");
    }
}

#[test]
fn an_open_that_fails_within_its_limit_reports_the_exit_status() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let script = dir.path().join("open");
    std::fs::write(&script, "#!/bin/sh\nexit 3\n").expect("the script is written");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .expect("the script is executable");
    let program = script.to_str().expect("utf-8 path");

    for limit in limits_with_time_to_spare() {
        let error =
            open_url_via(program, "https://example.org", &limit).expect_err("the program fails");

        assert_eq!(
            format!("{error:#}"),
            "open exited with exit status: 3",
            "{limit:?}"
        );
    }
}
