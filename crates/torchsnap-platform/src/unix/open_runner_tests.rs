// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;

use super::*;

/// Writes an executable shell script `name` with `body` into `dir`.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}")).expect("the script is written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("the script is executable");
    path
}

/// The command that runs `program` with `target`.
fn command(program: &Path, target: &str) -> Command {
    let mut command = Command::new(program);
    command.arg(target);
    command
}

/// Runs `program` alone under `limit`, as macOS runs open(1).
fn run(program: &Path, limit: &OpenLimit) -> anyhow::Result<()> {
    run_until_one_succeeds(
        vec![command(program, "https://example.org")],
        limit,
        AtLimit::Stop,
    )
}

/// A program that records its run in `<script>.ran`, and in
/// `<script>.stdin` whether its standard input is `/dev/null`.
struct Recorder {
    dir: tempfile::TempDir,
    program: PathBuf,
}

impl Recorder {
    fn new() -> Self {
        Self::exiting_with(0)
    }

    fn exiting_with(code: u8) -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let program = script(
            dir.path(),
            "open",
            &format!(
                "touch \"$0.ran\"\n\
                 if [ /dev/stdin -ef /dev/null ]; then echo null; else echo inherited; fi > \"$0.stdin\"\n\
                 exit {code}\n"
            ),
        );
        Self { dir, program }
    }

    fn ran(&self) -> bool {
        self.dir.path().join("open.ran").exists()
    }

    fn stdin(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("open.stdin"))
            .expect("the script ran")
            .trim()
            .to_owned()
    }
}

#[test]
fn a_command_gets_the_home_directory_as_its_working_directory() {
    let command = in_home_directory(Command::new("true"), Some(Path::new("/home/ada")));

    assert_eq!(command.get_current_dir(), Some(Path::new("/home/ada")));
}

#[test]
fn a_command_keeps_its_working_directory_where_home_is_unknown() {
    let command = in_home_directory(Command::new("true"), None);

    assert_eq!(command.get_current_dir(), None);
}

#[test]
fn a_program_of_the_walk_runs_in_the_home_directory() {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    let dir = tempfile::tempdir().expect("a temporary directory is created");
    let program = script(dir.path(), "where", "pwd -P > \"$0.cwd\"\n");

    run(&program, &OpenLimit::default()).expect("the program succeeds");

    let ran_in = std::fs::read_to_string(dir.path().join("where.cwd"))
        .expect("the program recorded its directory");
    assert_eq!(
        Path::new(ran_in.trim()),
        home.canonicalize().expect("home exists")
    );
}

#[test]
fn a_missing_program_is_reported_as_could_not_start() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let error = run(&dir.path().join("open"), &OpenLimit::none()).expect_err("no such program");

    assert_eq!(
        format!("{error:#}"),
        "could not start open: No such file or directory (os error 2)"
    );
}

// Red only where the test runner's own standard input is not
// `/dev/null`; run it with `< Cargo.toml` to see it fail.
#[test]
fn the_program_reads_no_standard_input() {
    let recorder = Recorder::new();

    run(&recorder.program, &OpenLimit::none()).expect("the stub succeeds");

    assert_eq!(recorder.stdin(), "null");
}

#[test]
fn a_target_that_is_no_utf8_text_reaches_the_program_byte_for_byte() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let program = script(dir.path(), "open", "printf '%s' \"$1\" > \"$0.args\"\n");
    let target = std::ffi::OsStr::from_bytes(b"/tmp/caf\xe9-\xff");
    let mut command = Command::new(&program);
    command.arg(target);

    run_until_one_succeeds(vec![command], &OpenLimit::none(), AtLimit::Stop)
        .expect("the stub succeeds");

    let received = std::fs::read(dir.path().join("open.args")).expect("the script ran");
    assert_eq!(received, b"/tmp/caf\xe9-\xff");
}

// =========================================================
// The list of programs
// =========================================================

#[test]
fn the_walk_goes_past_a_missing_program_and_one_that_fails() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let failing = script(dir.path(), "failing", "exit 4\n");
    let recorder = Recorder::new();

    run_until_one_succeeds(
        vec![
            command(&dir.path().join("missing"), "target"),
            command(&failing, "target"),
            command(&recorder.program, "target"),
        ],
        &OpenLimit::none(),
        AtLimit::LetRun,
    )
    .expect("the last program succeeds");

    assert!(recorder.ran());
}

#[test]
fn the_walk_ends_at_the_first_program_that_succeeds() {
    let first = Recorder::new();
    let second = Recorder::new();

    run_until_one_succeeds(
        vec![
            command(&first.program, "target"),
            command(&second.program, "target"),
        ],
        &OpenLimit::none(),
        AtLimit::LetRun,
    )
    .expect("the first program succeeds");

    assert!(first.ran());
    assert!(!second.ran(), "the walk went on after a success");
}

#[test]
fn a_walk_in_which_every_program_fails_names_each_failure() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let failing = script(dir.path(), "failing", "exit 4\n");

    let error = run_until_one_succeeds(
        vec![
            command(&failing, "target"),
            command(&dir.path().join("missing"), "target"),
        ],
        &OpenLimit::none(),
        AtLimit::LetRun,
    )
    .expect_err("nothing succeeds");

    assert_eq!(
        format!("{error:#}"),
        "failing exited with exit status: 4; \
         could not start missing: No such file or directory (os error 2)"
    );
}

#[test]
fn an_empty_list_opens_nothing() {
    let error = run_until_one_succeeds(Vec::new(), &OpenLimit::none(), AtLimit::LetRun)
        .expect_err("nothing to run");
    assert_eq!(error.to_string(), "there is no program to open with");
}

// =========================================================
// The limit of a run
//
// A stand-in that never exits on its own shows whether the wait
// ends and the process with it. The tests learn both from a FIFO
// the stand-in holds open, so no test sleeps.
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
    program: PathBuf,
}

impl Blocker {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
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
        let program = script(
            dir.path(),
            "open",
            "echo $$ > \"$0.pid\"\n\
             exec 3>\"$0.alive\"\n\
             exec 4<\"$0.never\"\n",
        );
        Self { dir, program }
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

    fn pid(&self) -> Option<libc::pid_t> {
        std::fs::read_to_string(self.dir.path().join("open.pid"))
            .ok()
            .and_then(|text| text.trim().parse::<libc::pid_t>().ok())
    }

    /// Kills the stand-in and releases the reader of its FIFO, so a
    /// failing test leaves no process or thread behind.
    fn kill(&self) {
        if let Some(pid) = self.pid() {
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

/// Runs the stand-in under `limit` on a thread of its own.
fn run_on_a_thread(
    blocker: &Blocker,
    limit: OpenLimit,
    at_limit: AtLimit,
) -> mpsc::Receiver<anyhow::Result<()>> {
    let program = blocker.program.clone();
    let (result, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        report(
            &result,
            run_until_one_succeeds(
                vec![command(&program, "https://example.org")],
                &limit,
                at_limit,
            ),
        );
    });
    receiver
}

#[test]
fn a_cancelled_run_that_stops_kills_the_program_and_returns_an_error() {
    let blocker = Blocker::new();
    let stages = blocker.watch();
    let cancel = Arc::new(AtomicBool::new(false));
    let result = run_on_a_thread(
        &blocker,
        OpenLimit {
            deadline: None,
            cancel: Some(Arc::clone(&cancel)),
        },
        AtLimit::Stop,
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
/// may reach the deadline before the thread starts the program, or before
/// the stand-in opens its FIFO; both still end with nothing running.
#[test]
fn a_run_that_stops_past_its_deadline_kills_the_program_and_returns_an_error() {
    let blocker = Blocker::new();
    let stages = blocker.watch();
    let started = Instant::now();
    let limit = Duration::from_millis(300);
    let result = run_on_a_thread(
        &blocker,
        OpenLimit {
            deadline: Some(started + limit),
            cancel: None,
        },
        AtLimit::Stop,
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

#[test]
fn a_cancelled_run_that_lets_run_leaves_the_program_running() {
    let blocker = Blocker::new();
    let stages = blocker.watch();
    let cancel = Arc::new(AtomicBool::new(false));
    let result = run_on_a_thread(
        &blocker,
        OpenLimit {
            deadline: None,
            cancel: Some(Arc::clone(&cancel)),
        },
        AtLimit::LetRun,
    );
    assert_eq!(
        within(&stages, &blocker, "the start of open"),
        Stage::Started
    );

    cancel.store(true, Ordering::SeqCst);

    let error = within(&result, &blocker, "the end of the cancelled open")
        .expect_err("a cancelled open fails");
    assert_eq!(format!("{error:#}"), "open was cancelled and left running");
    let pid = blocker.pid().expect("the stand-in wrote its pid");
    // SAFETY: signal 0 only asks whether the process exists.
    let alive = unsafe { libc::kill(pid, 0) } == 0;
    blocker.kill();
    assert!(alive, "the stand-in was ended");
    assert_eq!(within(&stages, &blocker, "the end of open"), Stage::Ended);
}

#[test]
fn a_walk_whose_limit_is_reached_runs_no_further_program() {
    let blocker = Blocker::new();
    let stages = blocker.watch();
    let second = Recorder::new();
    let limit = OpenLimit {
        deadline: Some(Instant::now() + Duration::from_millis(300)),
        cancel: None,
    };

    let error = run_until_one_succeeds(
        vec![
            command(&blocker.program, "target"),
            command(&second.program, "target"),
        ],
        &limit,
        AtLimit::LetRun,
    )
    .expect_err("the first program outlives the limit");

    blocker.kill();
    assert!(
        format!("{error:#}").starts_with("open "),
        "unexpected error: {error:#}"
    );
    assert!(!second.ran(), "the walk went on past the limit");
    // The reader ends once the stand-in is gone, so no thread stays.
    assert_eq!(
        within(&stages, &blocker, "the start of open"),
        Stage::Started
    );
}

/// A program that writes its pid to `<script>.pid` and its process
/// group to `<script>.pgid`.
struct GroupReporter {
    dir: tempfile::TempDir,
    program: PathBuf,
}

impl GroupReporter {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let program = script(
            dir.path(),
            "open",
            "echo $$ > \"$0.pid\"\n\
             ps -o pgid= -p $$ > \"$0.pgid\"\n",
        );
        Self { dir, program }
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

fn a_limit_with_time_to_spare() -> OpenLimit {
    OpenLimit {
        deadline: Some(Instant::now() + GUARD_TIMEOUT),
        cancel: None,
    }
}

/// A run without a limit is never ended by the host, so it stays in the
/// caller's process group, like any program the app starts.
#[test]
fn a_run_without_a_limit_stays_in_the_callers_process_group() {
    let reporter = GroupReporter::new();

    run(&reporter.program, &OpenLimit::none()).expect("the program succeeds");

    let (pid, group) = reporter.ids();
    assert_ne!(group, pid, "the run got a process group of its own");
}

#[test]
fn a_run_that_may_stop_its_program_gives_it_a_process_group_of_its_own() {
    let reporter = GroupReporter::new();

    run(&reporter.program, &a_limit_with_time_to_spare()).expect("the program succeeds");

    let (pid, group) = reporter.ids();
    assert_eq!(group, pid, "the run shares the caller's process group");
}

#[test]
fn a_run_that_lets_its_program_run_keeps_it_in_the_callers_process_group() {
    let reporter = GroupReporter::new();

    run_until_one_succeeds(
        vec![command(&reporter.program, "target")],
        &a_limit_with_time_to_spare(),
        AtLimit::LetRun,
    )
    .expect("the program succeeds");

    let (pid, group) = reporter.ids();
    assert_ne!(group, pid, "the run got a process group of its own");
}

#[test]
fn a_run_cancelled_before_it_starts_runs_nothing() {
    let recorder = Recorder::new();
    let limit = OpenLimit {
        deadline: None,
        cancel: Some(Arc::new(AtomicBool::new(true))),
    };

    let error = run(&recorder.program, &limit).expect_err("a cancelled open fails");

    assert_eq!(format!("{error:#}"), "open was cancelled before it started");
    assert!(!recorder.ran(), "the program ran");
}

#[test]
fn a_run_whose_deadline_has_passed_runs_nothing() {
    let recorder = Recorder::new();
    let limit = OpenLimit {
        deadline: Some(Instant::now()),
        cancel: None,
    };

    let error = run(&recorder.program, &limit).expect_err("an open without time fails");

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
        a_limit_with_time_to_spare(),
        OpenLimit {
            deadline: None,
            cancel: Some(Arc::new(AtomicBool::new(false))),
        },
    ]
}

#[test]
fn a_run_that_exits_within_its_limit_succeeds() {
    for at_limit in [AtLimit::Stop, AtLimit::LetRun] {
        for limit in limits_with_time_to_spare() {
            let recorder = Recorder::new();

            run_until_one_succeeds(vec![command(&recorder.program, "target")], &limit, at_limit)
                .unwrap_or_else(|error| panic!("{at_limit:?} {limit:?}: {error:#}"));

            assert!(recorder.ran(), "{limit:?}: the program did not run");
        }
    }
}

#[test]
fn a_run_that_fails_within_its_limit_reports_the_exit_status() {
    let recorder = Recorder::exiting_with(3);

    for limit in limits_with_time_to_spare() {
        let error = run(&recorder.program, &limit).expect_err("the program fails");

        assert_eq!(
            format!("{error:#}"),
            "open exited with exit status: 3",
            "{limit:?}"
        );
    }
}
