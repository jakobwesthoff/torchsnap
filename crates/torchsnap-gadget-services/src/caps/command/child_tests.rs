// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#[cfg(unix)]
use super::super::command_cap::resolve_program;
#[cfg(unix)]
use super::super::test_support::*;
#[cfg(unix)]
use super::super::*;
use super::*;
#[cfg(unix)]
use crate::gadget_source::argv_matcher::{self, CompiledCommandRule};

/// Runs `run_child_with_caps` the way `CommandCap::run` does, but
/// with a watchdog: a hang in the code under test fails the test
/// instead of blocking the suite.
#[cfg(unix)]
async fn run_raw(
    binary: &str,
    args: &[&str],
    stdin: Option<Vec<u8>>,
    timeout_ms: u64,
    max_output_bytes: u64,
) -> Result<CommandResult, CommandCapError> {
    let call = run_child_with_caps(
        raw_call(binary, args, stdin, timeout_ms, max_output_bytes),
        tokio::sync::oneshot::channel().1,
    );
    tokio::time::timeout(tokio::time::Duration::from_secs(15), call)
        .await
        .expect("the call outlived the watchdog, so the ceiling does not hold")
}

/// A call of `binary` in `/` with an empty environment.
#[cfg(unix)]
fn raw_call(
    binary: &str,
    args: &[&str],
    stdin: Option<Vec<u8>>,
    timeout_ms: u64,
    max_output_bytes: u64,
) -> ChildCall {
    ChildCall {
        binary: binary.to_owned(),
        program: resolve_program(binary, &macos_profile().search_path),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: PathBuf::from("/"),
        env: vec![],
        stdin,
        timeout_ms,
        max_output_bytes,
    }
}

/// 1 MiB is more than the two pipes and `cat` hold together.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn stdin_larger_than_the_pipe_buffer_reaches_a_child_that_echoes_it() {
    let stdin = vec![b'x'; 1 << 20];

    let result = run_raw("/bin/cat", &[], Some(stdin), 10_000, 2 << 20)
        .await
        .expect("cat echoes the input");

    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.stdout.len(), 1 << 20);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_never_reads_stdin_is_stopped_at_the_timeout() {
    let stdin = vec![b'x'; 1 << 20];

    let result = run_raw("/bin/sleep", &["20"], Some(stdin), 300, 1024).await;

    assert!(
        matches!(result, Err(CommandCapError::TimedOut)),
        "{result:?}"
    );
}

/// Runs `script` in a shell that first notes its pid on a fifo, and
/// returns the call's result. The clock is paused, and the call is
/// polled once and then left alone until the shell has exited, so the
/// readers find all of the shell's output in the pipes when the call goes
/// on. The drain grace then passes on the paused clock instead of half a
/// second of real time.
#[cfg(unix)]
async fn run_after_the_shell_exited(script: &str) -> Result<CommandResult, CommandCapError> {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let fifo = scratch.path().join("talk");
    make_fifo(&fifo);
    let fifo_arg = fifo.to_string_lossy().into_owned();
    let noted = format!("exec 3> \"$1\"; echo $$ >&3; exec 3>&-; {script}");
    let mut call = std::pin::pin!(run_child_with_caps(
        raw_call(
            "/bin/sh",
            &["-c", &noted, "sh", &fifo_arg],
            None,
            10_000,
            1024
        ),
        tokio::sync::oneshot::channel().1,
    ));

    poll_once(call.as_mut()).await;
    let listener = listen(fifo);
    let pid = hear_pid(&listener).await;
    assert_eq!(
        exited_unreaped(pid).await,
        ChildEnd {
            code: libc::CLD_EXITED,
            status: 0
        },
        "the shell exits by itself"
    );
    call.await
}

/// A process the command started still holds the pipes when the drain
/// grace ends. The command's own status and the output it wrote are
/// the result; the call does not report a timeout for a command that
/// exited.
#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_background_process_holding_stdout_does_not_hold_the_call() {
    let result = run_after_the_shell_exited("sleep 20 & echo done")
        .await
        .expect("the shell exited, so its status is the result");

    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.stdout, b"done\n");
    assert!(result.output_incomplete);
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_background_process_holding_only_stderr_keeps_what_both_pipes_delivered() {
    let result = run_after_the_shell_exited("echo out; echo err >&2; sleep 20 >/dev/null &")
        .await
        .expect("the shell exited, so its status is the result");

    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.stdout, b"out\n");
    assert_eq!(result.stderr, b"err\n");
    assert!(result.output_incomplete);
}

/// The stdout reader ends at the first byte past the cap even though
/// its pipe stays open, so the overflow is known while the stderr
/// reader still waits for the background process.
#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn too_much_output_while_a_background_process_holds_a_pipe_is_output_too_large() {
    let result = run_after_the_shell_exited("head -c 2000 /dev/zero; sleep 20 >/dev/null &").await;

    assert!(
        matches!(result, Err(CommandCapError::OutputTooLarge(..))),
        "{result:?}"
    );
}

/// A program that ignores the closed pipe and keeps running is killed once
/// its output passes the cap, and its call ends then and not at the timeout.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_runs_on_after_too_much_output_is_killed() {
    for redirect in ["", " >&2"] {
        let script = format!("trap '' PIPE; head -c 2000 /dev/zero{redirect}; exec sleep 1000");

        let result = run_raw("/bin/sh", &["-c", &script], None, 10_000, 1024).await;

        match result {
            Err(CommandCapError::OutputTooLarge(stdout, stderr)) => {
                assert_eq!(stdout.len() + stderr.len(), 1024, "{script}");
            }
            other => panic!("expected OutputTooLarge for `{script}`, got {other:?}"),
        }
    }
}

/// Pins the flag against being set on every result.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_lets_go_of_its_pipes_has_complete_output() {
    let result = run_raw("/bin/sh", &["-c", "echo done"], None, 10_000, 1024)
        .await
        .expect("the shell runs");

    assert_eq!(result.stdout, b"done\n");
    assert!(!result.output_incomplete);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_exits_without_reading_stdin_reports_the_write_error() {
    let stdin = vec![b'x'; 1 << 20];

    let result = run_raw("/usr/bin/true", &[], Some(stdin), 10_000, 1024).await;

    assert!(
        matches!(result, Err(CommandCapError::SpawnFailed { .. })),
        "{result:?}"
    );
}

/// The write fails while the child still runs, so the call ends on the
/// failed write and not on the child's exit or the timeout.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_closes_stdin_and_keeps_running_reports_the_write_error() {
    let stdin = vec![b'x'; 1 << 20];

    let result = run_raw(
        "/bin/sh",
        &["-c", "exec 0<&-; exec sleep 20"],
        Some(stdin),
        10_000,
        1024,
    )
    .await;

    match result {
        Err(CommandCapError::SpawnFailed { message, source }) => {
            assert_eq!(message, "writing stdin");
            assert!(source.is_some(), "the write error is kept as the cause");
        }
        other => panic!("expected SpawnFailed, got {other:?}"),
    }
}

// ─── waiting for the child, not for the clock ─────────
//
// A test that must hold on a loaded machine waits for what the child
// reports on a fifo, and leaves the call unpolled meanwhile: an
// unpolled call sends no signal and passes no grace, as on a runtime
// that is slow to come back to it.

/// How long a test waits for a child before it fails. It only ends a
/// test that would otherwise hang, so it is generous.
#[cfg(unix)]
const CHILD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(unix)]
fn make_fifo(path: &std::path::Path) {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("path has no NUL");
    // SAFETY: `c_path` is a valid NUL-terminated string.
    let made = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
    assert_eq!(made, 0, "mkfifo failed");
}

/// Runs the blocking `wait` and returns what it returns, failing with
/// `what` after `CHILD_TIMEOUT`. The guard is real time, so a paused
/// clock does not end it early.
#[cfg(unix)]
async fn wait_blocking<T: Send + 'static>(
    what: &'static str,
    wait: impl FnOnce() -> T + Send + 'static,
) -> T {
    tokio::task::spawn_blocking(move || {
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            torchsnap_base::best_effort::discard(
                done_tx.send(wait()),
                "a test that gave up no longer listens",
            );
        });
        done_rx.recv_timeout(CHILD_TIMEOUT).expect(what)
    })
    .await
    .expect("the waiting task does not panic")
}

/// What a test hears from a script on a fifo.
#[cfg(unix)]
#[derive(Debug, PartialEq)]
enum Heard {
    /// A line the script wrote.
    Line(String),
    /// The end of the file: every process that held the write end has
    /// exited.
    End,
}

#[cfg(unix)]
type Listener = std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<Heard>>>;

/// Reads `fifo` on a thread of its own and passes on what it hears.
/// The open blocks until the script opens the write end.
#[cfg(unix)]
fn listen(fifo: PathBuf) -> Listener {
    use std::io::BufRead;
    let (heard_tx, heard_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let file = std::fs::File::open(&fifo).expect("open the fifo");
        for line in std::io::BufReader::new(file).lines() {
            let line = line.expect("read the fifo");
            heard_tx.send(Heard::Line(line)).expect("the test listens");
        }
        heard_tx.send(Heard::End).expect("the test listens");
    });
    std::sync::Arc::new(std::sync::Mutex::new(heard_rx))
}

#[cfg(unix)]
async fn hear(listener: &Listener, what: &'static str) -> Heard {
    let listener = std::sync::Arc::clone(listener);
    wait_blocking(what, move || {
        listener
            .lock()
            .expect("one hear at a time")
            .recv()
            .expect("the listener sends the end before it stops")
    })
    .await
}

/// The process id a script wrote as its next line.
#[cfg(unix)]
async fn hear_pid(listener: &Listener) -> i32 {
    match hear(listener, "the script notes its pid").await {
        Heard::Line(pid) => pid.parse().expect("a process id"),
        Heard::End => panic!("the script ended before it noted its pid"),
    }
}

/// How a child ended, as `waitid` reports it: `code` is `CLD_EXITED`
/// with the exit status, or `CLD_KILLED` with the signal.
#[cfg(unix)]
#[derive(Debug, PartialEq)]
struct ChildEnd {
    code: i32,
    status: i32,
}

/// Waits until the child `pid` has exited and leaves it unreaped, so
/// that the call under test collects its status on its next poll.
#[cfg(unix)]
async fn exited_unreaped(pid: i32) -> ChildEnd {
    wait_blocking("the child exits", move || {
        let pid = libc::id_t::try_from(pid).expect("a process id is positive");
        loop {
            // SAFETY: `siginfo_t` is plain data, valid as all zeros.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: `info` is a valid out-pointer; WNOWAIT leaves the
            // child waitable.
            let waited =
                unsafe { libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOWAIT) };
            if waited == 0 {
                return ChildEnd {
                    code: info.si_code,
                    // SAFETY: `waitid` filled `info` for a child, so the
                    // status field is the one set.
                    status: unsafe { info.si_status() },
                };
            }
            let error = std::io::Error::last_os_error();
            assert_eq!(
                error.kind(),
                std::io::ErrorKind::Interrupted,
                "waitid {pid}: {error}"
            );
        }
    })
    .await
}

/// Polls `call` once and leaves it pending; it must not end.
#[cfg(unix)]
async fn poll_once<F>(mut call: std::pin::Pin<&mut F>)
where
    F: Future,
    F::Output: std::fmt::Debug,
{
    std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(outcome) = call.as_mut().poll(cx) {
            panic!("the call ended on a single poll: {outcome:?}");
        }
        std::task::Poll::Ready(())
    })
    .await;
}

// ─── no process outlives the call ─────────────────────

/// The shell exits at once, but the `sleep` it started holds the pipes,
/// so the call is still draining them when its ceiling passes. The
/// clock is paused and the call left unpolled until the shell is
/// waitable; the ceiling's poll reaps the shell before it looks at the
/// clock, so the timeout comes after the reap however slow the machine
/// is.
#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_timeout_after_the_child_was_reaped_still_ends_its_group() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let fifo = scratch.path().join("talk");
    make_fifo(&fifo);
    let fifo_arg = fifo.to_string_lossy().into_owned();
    let ceiling_ms = 300;
    // The `sleep` keeps the fifo open, so the fifo ends when the
    // group's last process is gone.
    let script = "exec 3> \"$1\"; echo $$ >&3; sleep 1000 & echo x";
    let mut call = std::pin::pin!(run_child_with_caps(
        raw_call(
            "/bin/sh",
            &["-c", script, "sh", &fifo_arg],
            None,
            ceiling_ms,
            1024
        ),
        tokio::sync::oneshot::channel().1,
    ));

    poll_once(call.as_mut()).await;
    // The shell waits in `exec 3>` until the fifo has a reader, so it
    // cannot exit, and be reaped, within the poll that spawns it.
    let listener = listen(fifo);
    let pid = hear_pid(&listener).await;
    assert_eq!(
        exited_unreaped(pid).await,
        ChildEnd {
            code: libc::CLD_EXITED,
            status: 0
        },
        "the shell exits by itself before the ceiling"
    );
    tokio::time::advance(tokio::time::Duration::from_millis(ceiling_ms)).await;
    let result = call.await;

    assert!(
        matches!(result, Err(CommandCapError::TimedOut)),
        "{result:?}"
    );
    assert_eq!(
        hear(&listener, "the group ends").await,
        Heard::End,
        "the shell's group outlived the timeout"
    );
}

/// The shell notes its pid, starts a `sleep` that holds none of the
/// call's pipes, and exits. The call is left unpolled after its spawn
/// until the shell is waitable, so the readers have reached the end of
/// their files before the drain grace starts, however slow the machine
/// is.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_detached_process_does_not_outlive_a_normal_exit() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let fifo = scratch.path().join("talk");
    make_fifo(&fifo);
    let fifo_arg = fifo.to_string_lossy().into_owned();
    // The shell applies the redirections before it forks, so the
    // background process never holds the call's pipes. Redirecting
    // inside the forked process leaves a window in which it does.
    // The `sleep` keeps the fifo open, so the fifo ends when it is gone.
    let script = "exec 3> \"$1\"; echo $$ >&3; { sleep 1000 & } </dev/null >/dev/null 2>&1; exit 0";
    let mut call = std::pin::pin!(run_child_with_caps(
        raw_call(
            "/bin/sh",
            &["-c", script, "sh", &fifo_arg],
            None,
            10_000,
            1024
        ),
        tokio::sync::oneshot::channel().1,
    ));

    poll_once(call.as_mut()).await;
    // The shell waits in `exec 3>` until the fifo has a reader, so it
    // cannot exit, and be reaped, within the poll that spawns it.
    let listener = listen(fifo);
    let pid = hear_pid(&listener).await;
    assert_eq!(
        exited_unreaped(pid).await,
        ChildEnd {
            code: libc::CLD_EXITED,
            status: 0
        },
        "the shell exits by itself"
    );
    let result = call.await;

    let result = result.expect("the shell exits normally");
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(
        hear(&listener, "the detached process ends").await,
        Heard::End,
        "the detached process outlived the call"
    );
}

// ─── the drain of the pipes ───────────────────────────

/// A reader task that reaches the end of its pipe after `after`, or never.
fn reader_ending_after(
    after: Option<tokio::time::Duration>,
) -> tokio::task::JoinHandle<std::io::Result<()>> {
    tokio::spawn(async move {
        match after {
            Some(after) => tokio::time::sleep(after).await,
            None => std::future::pending().await,
        }
        Ok(())
    })
}

#[tokio::test(start_paused = true)]
async fn readers_at_the_end_of_their_pipes_end_the_drain_at_once() {
    let started = tokio::time::Instant::now();
    let mut stdout = reader_ending_after(Some(tokio::time::Duration::ZERO));
    let mut stderr = reader_ending_after(Some(tokio::time::Duration::ZERO));

    let drained = drain_pipes(&mut stdout, &mut stderr).await;

    assert!(drained.is_some());
    assert_eq!(started.elapsed(), tokio::time::Duration::ZERO);
}

/// A reader the runtime had not polled yet when the grace ended is not a
/// process that holds its pipe: a stalled machine ends the grace's timer
/// and the reader's wake-up in the same turn, in either order.
#[tokio::test(start_paused = true)]
async fn a_reader_the_runtime_polls_just_after_the_grace_still_counts() {
    let just_after = PIPE_DRAIN_GRACE + tokio::time::Duration::from_millis(10);
    let mut stdout = reader_ending_after(Some(just_after));
    let mut stderr = reader_ending_after(Some(tokio::time::Duration::ZERO));

    let drained = drain_pipes(&mut stdout, &mut stderr).await;

    assert!(drained.is_some(), "the reader ended 10 ms after the grace");
}

#[tokio::test(start_paused = true)]
async fn a_pipe_that_stays_open_ends_the_drain_with_nothing() {
    let started = tokio::time::Instant::now();
    let mut stdout = reader_ending_after(Some(tokio::time::Duration::ZERO));
    let mut stderr = reader_ending_after(None);

    let drained = drain_pipes(&mut stdout, &mut stderr).await;

    assert!(drained.is_none());
    assert_eq!(started.elapsed(), PIPE_DRAIN_GRACE + READER_CATCH_UP);
}

// ─── what a pipe reader keeps ─────────────────────────

/// A reader that yields `bytes`, then fails.
struct FailsAfter {
    bytes: Option<Vec<u8>>,
}

impl tokio::io::AsyncRead for FailsAfter {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.bytes.take() {
            Some(bytes) => {
                buf.put_slice(&bytes);
                std::task::Poll::Ready(Ok(()))
            }
            None => std::task::Poll::Ready(Err(std::io::Error::other("the pipe broke"))),
        }
    }
}

/// Feeds `bytes` through a pipe that stays open after them, which is
/// how the reader of a held pipe looks, and returns what was captured
/// once the reader finished or, when it did not, as it stands.
async fn captured_from(bytes: &[u8], cap: u64) -> Captured {
    use tokio::io::AsyncWriteExt;
    let (mut writer, reader) = tokio::io::duplex(64 * 1024);
    let capture = SharedCapture::default();
    let reading = tokio::spawn(read_capped(reader, cap, std::sync::Arc::clone(&capture)));
    writer.write_all(bytes).await.expect("the pipe takes it");
    // Closing the pipe is the end of file the reader waits for. An
    // overflowing reader has already returned and the close is no news
    // to it.
    drop(writer);
    reading
        .await
        .expect("the reader does not panic")
        .expect("the pipe reads");
    take_capture(&capture)
}

#[tokio::test]
async fn output_of_exactly_the_cap_does_not_overflow() {
    let captured = captured_from(&[b'x'; 1024], 1024).await;

    assert_eq!(captured.bytes.len(), 1024);
    assert!(!captured.overflowed);
}

#[tokio::test]
async fn one_byte_past_the_cap_overflows_and_is_cut_to_the_cap() {
    let captured = captured_from(&[b'x'; 1025], 1024).await;

    assert_eq!(captured.bytes.len(), 1024);
    assert!(captured.overflowed);
}

#[tokio::test]
async fn a_reader_ends_with_the_error_of_its_pipe() {
    let reader = FailsAfter {
        bytes: Some(b"partial".to_vec()),
    };

    let outcome = read_capped(reader, 1024, SharedCapture::default()).await;

    assert!(outcome.is_err());
}

// ─── the awaited twin ─────────────────────────────────

// ─── a child that holds back the terminate signal ─────
//
// A child that the terminate signal ends at once can be gone before
// the poll that sent the signal checks on it, and that poll then reaps
// it, so nothing is left to look at. A shell trap does not hold the
// signal back reliably: bash 3.2, macOS's `sh`, can leave a trapped
// signal pending while it blocks in `wait`. The child is therefore the
// test binary itself, running `term_helper` alone.

/// Names the directory with `term_helper`'s fifos `talk` and `go`. Set
/// only for the child that `firing_the_kill_...` starts.
#[cfg(unix)]
const TERM_HELPER_DIR: &str = "TORCHSNAP_TEST_TERM_HELPER_DIR";

#[cfg(unix)]
const TERM_HELPER_TEST: &str = "caps::command::child::tests::term_helper";

/// The libtest arguments that run `term_helper` alone.
#[cfg(unix)]
const TERM_HELPER_ARGS: [&str; 3] = ["--exact", TERM_HELPER_TEST, "--test-threads=1"];

/// The write end of the pipe on which `term_helper`'s handler reports
/// the terminate signal.
#[cfg(unix)]
static TERM_HEARD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

#[cfg(unix)]
extern "C" fn note_term(_signal: libc::c_int) {
    let fd = TERM_HEARD.load(std::sync::atomic::Ordering::Relaxed);
    // SAFETY: `write` is async-signal-safe, and the byte outlives the
    // call.
    unsafe { libc::write(fd, [1u8].as_ptr().cast(), 1) };
}

/// The child of `firing_the_kill_...`; in every other run of the suite
/// it returns at once. Its handler catches the terminate signal, so the
/// signal does not end it on arrival, and reports it on a pipe. A mask
/// would not do: it belongs to one thread, and the harness has others.
/// The helper notes its pid on `talk`, waits for a line on `go`, then
/// for the handler's report, and ends itself by the terminate signal
/// with the default action restored.
#[cfg(unix)]
#[test]
fn term_helper() {
    use std::io::{BufRead, Read, Write};
    use std::os::fd::FromRawFd;

    let Some(dir) = std::env::var_os(TERM_HELPER_DIR) else {
        return;
    };
    let dir = PathBuf::from(dir);

    let mut heard = [0; 2];
    // SAFETY: `heard` has room for the two descriptors.
    let piped = unsafe { libc::pipe(heard.as_mut_ptr()) };
    assert_eq!(piped, 0, "pipe: {}", std::io::Error::last_os_error());
    TERM_HEARD.store(heard[1], std::sync::atomic::Ordering::Relaxed);
    // SAFETY: `sigaction` is plain data, valid as all zeros, and the
    // handler calls only `write`.
    let installed = unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        let handler: extern "C" fn(libc::c_int) = note_term;
        action.sa_sigaction = handler as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut())
    };
    assert_eq!(
        installed,
        0,
        "sigaction: {}",
        std::io::Error::last_os_error()
    );

    let mut talk = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("talk"))
        .expect("open talk");
    writeln!(talk, "{}", std::process::id()).expect("note the pid");
    let go = std::fs::File::open(dir.join("go")).expect("open go");
    let mut line = String::new();
    std::io::BufReader::new(go)
        .read_line(&mut line)
        .expect("wait for go");
    // SAFETY: the read end is open and owned by nothing else.
    let mut heard_read = unsafe { std::fs::File::from_raw_fd(heard[0]) };
    heard_read
        .read_exact(&mut [0u8])
        .expect("wait for the terminate signal");

    // SAFETY: both take plain integers; `raise` signals this thread,
    // and the default action ends the process.
    unsafe {
        libc::signal(libc::SIGTERM, libc::SIG_DFL);
        libc::raise(libc::SIGTERM);
    }
    unreachable!("the terminate signal ends the helper");
}

/// A cap like `cap_with_spawn_base`'s that may also run `term_helper`,
/// with its fifos below `fifo_root`.
#[cfg(unix)]
fn term_helper_cap(
    root: &std::path::Path,
    fifo_root: &std::path::Path,
) -> (CommandCap, PathBuf, String) {
    use argv_matcher::CompiledArgvConstraint as C;
    let base = root.join("spawn-base");
    std::fs::create_dir_all(&base).expect("spawn base");
    let binary = std::env::current_exe()
        .expect("the test binary's path")
        .to_string_lossy()
        .into_owned();
    let cap = CommandCap::from_compiled_rules(
        vec![CompiledCommandRule {
            binary: binary.clone(),
            argv: TERM_HELPER_ARGS
                .iter()
                .map(|arg| C::Literal((*arg).into()))
                .collect(),
            cwd: None,
            env: vec![(
                TERM_HELPER_DIR.into(),
                C::PathUnder(fifo_root.canonicalize().expect("canonical fifo root")),
            )],
            bounds: Default::default(),
        }],
        gadget_paths(root, "spawner").gadget_data,
    )
    .with_spawn_base(base.clone());
    (cap, base, binary)
}

/// The kill sends the group a terminate signal, which ends the child.
/// The child holds the signal back until the test has seen the call
/// stay pending after the poll that sent it; the call is then left
/// unpolled until the child has exited, so no kill signal can follow,
/// and the dirs are checked after the child is gone.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn firing_the_kill_ends_the_child_and_keeps_the_dirs_until_it_has_exited() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base, helper) = term_helper_cap(root.path(), scratch.path());
    let talk = scratch.path().join("talk");
    let go = scratch.path().join("go");
    make_fifo(&talk);
    make_fifo(&go);
    let mut opts = options(&TERM_HELPER_ARGS);
    opts.env = vec![(
        TERM_HELPER_DIR.into(),
        scratch.path().to_string_lossy().into_owned(),
    )];
    opts.timeout_ms = Some(60_000);
    let (future, kill) = cap.start(&helper, opts).expect("the helper starts");
    let mut call = std::pin::pin!(future);
    let listener = listen(talk);

    let pid = tokio::select! {
        outcome = call.as_mut() => panic!("the call ended before the kill: {outcome:?}"),
        pid = hear_pid(&listener) => pid,
    };
    assert_eq!(entries(&base).len(), 1, "the dirs exist while it runs");
    kill.send(()).expect("the future still listens");
    poll_once(call.as_mut()).await;
    wait_blocking("the helper takes the go", move || {
        use std::io::Write;
        let mut go = std::fs::OpenOptions::new()
            .write(true)
            .open(go)
            .expect("open go");
        writeln!(go, "go").expect("send the go");
    })
    .await;

    assert_eq!(hear(&listener, "the child exits").await, Heard::End);
    assert_eq!(
        exited_unreaped(pid).await,
        ChildEnd {
            code: libc::CLD_KILLED,
            status: libc::SIGTERM
        },
        "the terminate signal ended the child"
    );
    assert_eq!(entries(&base).len(), 1, "the dirs outlast the child");
    let ended = tokio::time::timeout(CHILD_TIMEOUT, call)
        .await
        .expect("the kill ends the call");

    assert!(ended.is_err(), "a killed command is no result: {ended:?}");
    // SAFETY: signal 0 only asks whether the process exists.
    let exists = unsafe { libc::kill(pid, 0) } == 0;
    assert!(!exists, "the call did not reap the child {pid}");
    assert_eq!(entries(&base), Vec::<String>::new());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_future_without_a_kill_ends_the_child() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, _base) = cap_with_spawn_base(root.path());
    let fifo = scratch.path().join("alive");
    make_fifo(&fifo);
    // `exec` makes `sleep` the child itself, holding the fifo's write
    // end: the read below sees the end of the file only when it dies.
    let script = format!("exec 3> '{}'; exec sleep 30", fifo.display());
    let mut opts = options(&["-c", &script]);
    opts.timeout_ms = Some(60_000);
    let (future, _kill) = cap.start("/bin/sh", opts).expect("sh starts");
    let task = tokio::spawn(future);
    let (opened_tx, opened_rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(&fifo).expect("open the fifo");
        opened_tx.send(()).expect("the test listens");
        let mut sink = Vec::new();
        file.read_to_end(&mut sink)
            .expect("read until the writers are gone");
    });
    opened_rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the child opened the fifo");

    task.abort();
    torchsnap_base::best_effort::discard(task.await, "the aborted task ends with a cancellation");

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        reader.join().expect("the reader ends");
        done_tx.send(()).expect("the test listens");
    });
    done_rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the child survived the drop of its future");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_kill_fired_before_the_spawn_starts_no_child() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());
    let witness = scratch.path().join("ran");
    let script = format!("echo ran > '{}'", witness.display());
    let (future, kill) = cap
        .start("/bin/sh", options(&["-c", &script]))
        .expect("sh starts");
    kill.send(()).expect("the future still listens");

    let result = future.await;

    assert!(result.is_err(), "{result:?}");
    assert!(!witness.exists(), "a child was spawned after the kill");
    assert_eq!(entries(&base), Vec::<String>::new());
}

/// No real child can be made to fail a read of its own pipe, so the readers'
/// ends are made up here.
#[test]
fn a_failed_reader_fails_the_call_and_names_its_pipe() {
    let failed = || Ok(Err(std::io::Error::other("pipe broke")));

    for (ends, pipe) in [
        ((failed(), Ok(Ok(()))), "stdout"),
        ((Ok(Ok(())), failed()), "stderr"),
    ] {
        let result = finished_call(
            std::process::ExitStatus::default(),
            Some(ends),
            &SharedCapture::default(),
            &SharedCapture::default(),
        );

        let expected = format!("reading {pipe}: pipe broke");
        assert!(
            matches!(&result, Err(CommandCapError::Other(text)) if *text == expected),
            "{result:?}"
        );
    }
}
