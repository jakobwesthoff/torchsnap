// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Process spawn with timeout and output capping
// =========================================================

use std::path::PathBuf;

use super::{CommandCapError, CommandResult};

/// What a child is started with.
pub(super) struct ChildCall {
    /// The name the rule gives, which the child gets as `argv[0]`.
    pub(super) binary: String,
    /// The file `binary` resolved to when the call was checked, or why it
    /// did not resolve.
    pub(super) program: std::io::Result<PathBuf>,
    pub(super) args: Vec<String>,
    pub(super) cwd: PathBuf,
    pub(super) env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    pub(super) stdin: Option<Vec<u8>>,
    pub(super) timeout_ms: u64,
    pub(super) max_output_bytes: u64,
}

pub(super) async fn run_child_with_caps(
    call: ChildCall,
    mut killed: tokio::sync::oneshot::Receiver<()>,
) -> Result<CommandResult, CommandCapError> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    use tokio::sync::oneshot::error::TryRecvError;

    let ChildCall {
        binary,
        program,
        args,
        cwd,
        env,
        stdin: stdin_bytes,
        timeout_ms,
        max_output_bytes,
    } = call;

    // A kill that arrived while the call waited to start ends it before a
    // child exists. A dropped sender is no kill.
    let mut killed = match killed.try_recv() {
        Ok(()) => return Err(cancelled()),
        Err(TryRecvError::Empty) => Some(killed),
        Err(TryRecvError::Closed) => None,
    };

    let program =
        program.map_err(|e| CommandCapError::spawn_failed_by(format!("spawn `{binary}`"), e))?;
    let mut command = tokio::process::Command::new(&program);
    command
        .args(&args)
        .current_dir(&cwd)
        .env_clear()
        .envs(env)
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A future dropped mid-run ends its child; the group is ended by
        // the kill path or the tail of this function.
        .kill_on_drop(true);

    // The child runs the file that was checked, under the name the rule
    // gives, since a program may read which name started it.
    #[cfg(unix)]
    command.process_group(0).arg0(&binary);

    let mut child = command
        .spawn()
        .map_err(|e| CommandCapError::spawn_failed_by(format!("spawn `{binary}`"), e))?;
    // Saved now: the id is gone once the child is reaped, and the group
    // outlives it.
    let group = child.id();

    let stdout = child
        .stdout
        .take()
        .expect("stdout configured to piped on spawn");
    let stderr = child
        .stderr
        .take()
        .expect("stderr configured to piped on spawn");

    // The readers run before stdin is written: a child that answers
    // while it is still being fed fills its stdout pipe, and nothing
    // drains it otherwise. The writer is a task of its own because a
    // child that never reads stdin blocks the write for good.
    let stdout_capture = SharedCapture::default();
    let stderr_capture = SharedCapture::default();
    let too_much = std::sync::Arc::new(tokio::sync::Notify::new());
    let mut stdout_task = tokio::spawn(read_pipe(
        stdout,
        max_output_bytes,
        std::sync::Arc::clone(&stdout_capture),
        std::sync::Arc::clone(&too_much),
    ));
    let mut stderr_task = tokio::spawn(read_pipe(
        stderr,
        max_output_bytes,
        std::sync::Arc::clone(&stderr_capture),
        std::sync::Arc::clone(&too_much),
    ));
    let mut stdin_task = stdin_bytes.and_then(|bytes| {
        child
            .stdin
            .take()
            .map(|mut child_stdin| tokio::spawn(async move { child_stdin.write_all(&bytes).await }))
    });

    // Writing stdin, waiting and draining share one ceiling. Tasks
    // are aborted, not awaited, when it passes: a grandchild that
    // outlives the group kill keeps the pipes open, and awaiting a
    // reader would wait for it.
    let timeout = tokio::time::Duration::from_millis(timeout_ms);
    let finished = tokio::select! {
        // First, as a child that is cut off in its output often fails to
        // take its stdin as well, and the output is the cause to report.
        biased;
        () = too_much.notified() => Err(CommandCapError::OutputTooLarge(
            take_capture(&stdout_capture, None).bytes,
            take_capture(&stderr_capture, None).bytes,
        )),
        () = kill_requested(&mut killed) => Err(cancelled()),
        finished = tokio::time::timeout(timeout, async {
        let status = loop {
            tokio::select! {
                status = child.wait() => break status,
                Some(joined) = async {
                    match stdin_task.as_mut() {
                        Some(writing) => Some(writing.await),
                        None => None,
                    }
                }, if stdin_task.is_some() => {
                    // A finished handle must not be polled again, whatever
                    // the task's outcome was.
                    stdin_task = None;
                    if let Ok(Err(e)) = joined {
                        return Err(CommandCapError::spawn_failed_by("writing stdin", e));
                    }
                }
            }
        };
        let status =
            status.map_err(|e| CommandCapError::spawn_failed_by("waiting for child", e))?;

        // A child that exited without reading all of stdin leaves the
        // write failing, which the select above may not have seen yet.
        if let Some(writing) = stdin_task.as_mut()
            && let Ok(Ok(Err(e))) = tokio::time::timeout(PIPE_DRAIN_GRACE, writing).await
        {
            return Err(CommandCapError::spawn_failed_by("writing stdin", e));
        }

        // The child is gone, so only a process that inherited the
        // pipes can keep them open.
        let drained = drain_pipes(&mut stdout_task, &mut stderr_task).await;
        Ok((status, drained))
    }) => finished.unwrap_or(Err(CommandCapError::TimedOut)),
    };

    let abort_pipes = |stdin_task: &Option<tokio::task::JoinHandle<std::io::Result<()>>>| {
        stdout_task.abort();
        stderr_task.abort();
        if let Some(stdin_task) = stdin_task {
            stdin_task.abort();
        }
    };

    let outcome = match finished {
        Ok((status, Some((stdout_end, stderr_end)))) => {
            abort_pipes(&stdin_task);
            finished_call(
                status,
                take_capture(&stdout_capture, Some(stdout_end)),
                take_capture(&stderr_capture, Some(stderr_end)),
                false,
            )
        }
        Ok((status, None)) => {
            // The child exited but something it started still holds its
            // pipes, or a reader got no time to reach the end of its file.
            // The status is the child's own, so it is the result; the
            // output is what the readers had by now.
            abort_pipes(&stdin_task);
            finished_call(
                status,
                take_capture(&stdout_capture, None),
                take_capture(&stderr_capture, None),
                true,
            )
        }
        Err(error) => {
            abort_pipes(&stdin_task);
            torchsnap_base::best_effort::discard(
                kill_child_with_grace(&mut child, group).await,
                "the error is the one reported; the kill is cleanup",
            );
            Err(error)
        }
    };

    // A command does not outlive its call: whatever it started in its
    // group, a background process included, ends with it. When the group is
    // already empty its id could belong to another group by now; that is
    // accepted as very unlikely, since the id was the child's own a moment
    // ago.
    signal_group(group, GroupSignal::Kill);
    outcome
}

/// Completes when a kill is fired. A dropped sender is no kill: the wait
/// then never ends, so the call is bounded by its timeout alone.
async fn kill_requested(killed: &mut Option<tokio::sync::oneshot::Receiver<()>>) {
    if let Some(receiver) = killed
        && receiver.await.is_ok()
    {
        return;
    }
    std::future::pending::<()>().await;
}

/// The error of a call that was killed on request. Nobody reads it: the
/// request table has dropped the entry by the time the kill is fired.
fn cancelled() -> CommandCapError {
    CommandCapError::spawn_failed("the command was cancelled")
}

/// The result of a command that exited. `output_incomplete` says the readers
/// had not reached the end of the pipes when the call stopped waiting for them.
fn finished_call(
    status: std::process::ExitStatus,
    stdout: Captured,
    stderr: Captured,
    output_incomplete: bool,
) -> Result<CommandResult, CommandCapError> {
    let Captured {
        bytes: stdout_bytes,
        overflowed: stdout_over,
    } = stdout;
    let Captured {
        bytes: stderr_bytes,
        overflowed: stderr_over,
    } = stderr;

    if stdout_over || stderr_over {
        return Err(CommandCapError::OutputTooLarge(stdout_bytes, stderr_bytes));
    }

    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status.signal().map(signal_name)
    };
    #[cfg(not(unix))]
    let signal = None;

    Ok(CommandResult {
        exit_code: status.code(),
        signal,
        stdout: stdout_bytes,
        stderr: stderr_bytes,
        output_incomplete,
    })
}

/// How long the pipes of a child that has exited may stay open for
/// a process the child started.
const PIPE_DRAIN_GRACE: tokio::time::Duration = tokio::time::Duration::from_millis(500);

/// What the readers get on top of the grace to be polled. A machine that
/// stalls the whole runtime for the grace, or a worker that serves the
/// timer before the reader that is already at the end of its pipe, ends
/// the grace with output still unread in a pipe nobody holds.
const READER_CATCH_UP: tokio::time::Duration = tokio::time::Duration::from_millis(100);

/// Waits for both readers to reach the end of their pipes after the child
/// has exited, and gives `None` when a process the child started holds a
/// pipe open past the grace and the catch-up.
async fn drain_pipes(
    stdout_task: &mut tokio::task::JoinHandle<std::io::Result<()>>,
    stderr_task: &mut tokio::task::JoinHandle<std::io::Result<()>>,
) -> Option<(ReaderEnd, ReaderEnd)> {
    let mut drain = std::pin::pin!(async {
        let stdout = stdout_task.await;
        let stderr = stderr_task.await;
        (stdout, stderr)
    });
    if let Ok(drained) = tokio::time::timeout(PIPE_DRAIN_GRACE, &mut drain).await {
        return Some(drained);
    }
    tokio::time::timeout(READER_CATCH_UP, drain).await.ok()
}

/// What a pipe reader has read so far. The reader fills it while it runs,
/// so output read before the call gave up on the pipe is still there.
#[derive(Default)]
struct Captured {
    bytes: Vec<u8>,
    /// More than the cap arrived; `bytes` holds the first `cap` of them.
    overflowed: bool,
}

type SharedCapture = std::sync::Arc<std::sync::Mutex<Captured>>;

/// The two ways a reader task ends: its own result, or the join error of a
/// task that panicked or was aborted.
type ReaderEnd = Result<std::io::Result<()>, tokio::task::JoinError>;

/// Takes what `capture` holds. A reader that failed leaves nothing, as a
/// command whose pipe cannot be read has no output to report. A reader that
/// is still running (`end` is `None`) may append after this; the lines it
/// adds to the emptied buffer are never looked at.
fn take_capture(capture: &std::sync::Mutex<Captured>, end: Option<ReaderEnd>) -> Captured {
    let taken = std::mem::take(&mut *capture.lock().expect("no code panics under the lock"));
    match end {
        None | Some(Ok(Ok(()))) => taken,
        Some(Ok(Err(_)) | Err(_)) => Captured::default(),
    }
}

/// Reads a pipe of the child with [`read_capped`] and tells `too_much` when
/// more than `cap` bytes arrived. The pipe closes only after that, so the
/// call hears of the output before the child can fail on the closed pipe.
async fn read_pipe<R>(
    mut pipe: R,
    cap: u64,
    capture: SharedCapture,
    too_much: std::sync::Arc<tokio::sync::Notify>,
) -> std::io::Result<()>
where
    R: tokio::io::AsyncRead + Unpin,
{
    let end = read_capped(&mut pipe, cap, std::sync::Arc::clone(&capture)).await;
    let overflowed = capture
        .lock()
        .expect("no code panics under the lock")
        .overflowed;
    if overflowed {
        too_much.notify_one();
    }
    end
}

/// Reads `reader` into `capture` until its end, or until more than `cap`
/// bytes have arrived: reading one byte past the cap is how an overflow is
/// told from an output of exactly `cap` bytes.
async fn read_capped<R>(reader: R, cap: u64, capture: SharedCapture) -> std::io::Result<()>
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::AsyncReadExt;

    let mut reader = reader;
    let cap_usize = cap.try_into().unwrap_or(usize::MAX);
    let mut chunk = [0u8; 8192];
    loop {
        let read = reader.read(&mut chunk).await?;
        if read == 0 {
            return Ok(());
        }
        // The lock is never held across an await.
        let mut captured = capture.lock().expect("no code panics under the lock");
        captured.bytes.extend_from_slice(&chunk[..read]);
        if captured.bytes.len() > cap_usize {
            captured.bytes.truncate(cap_usize);
            captured.overflowed = true;
            return Ok(());
        }
    }
}

/// What to send to a command's process group.
#[derive(Clone, Copy)]
enum GroupSignal {
    Terminate,
    Kill,
}

/// Signal every process of the group `group`, the id of the child that led
/// it. It works after the child was reaped, when the child no longer knows
/// its id. A group that is gone answers with an error that is ignored.
fn signal_group(group: Option<u32>, signal: GroupSignal) {
    #[cfg(unix)]
    if let Some(group) = group {
        let signal = match signal {
            GroupSignal::Terminate => libc::SIGTERM,
            GroupSignal::Kill => libc::SIGKILL,
        };
        // SAFETY: `kill` takes plain integers and has no memory effects.
        unsafe {
            libc::kill(-(group as i32), signal);
        }
    }
    #[cfg(not(unix))]
    let _ = (group, signal);
}

/// How long the child gets to end after a terminate signal, and how long
/// the wait after the kill signal may take.
const KILL_GRACE: tokio::time::Duration = tokio::time::Duration::from_millis(250);

/// End the child and its group: terminate, a grace for the child to go,
/// then kill. The last wait is bounded as well, so a child that cannot be
/// reaped does not hold the call.
async fn kill_child_with_grace(
    child: &mut tokio::process::Child,
    group: Option<u32>,
) -> std::io::Result<()> {
    signal_group(group, GroupSignal::Terminate);
    #[cfg(not(unix))]
    torchsnap_base::best_effort::discard(child.start_kill(), "the child may be gone already");

    torchsnap_base::best_effort::discard(
        tokio::time::timeout(KILL_GRACE, child.wait()).await,
        "a child that outlasts the grace is killed next",
    );

    signal_group(group, GroupSignal::Kill);
    torchsnap_base::best_effort::discard(child.start_kill(), "the child may be gone already");
    torchsnap_base::best_effort::discard(
        tokio::time::timeout(KILL_GRACE, child.wait()).await,
        "the child is torn down, so its status no longer matters",
    );
    Ok(())
}

#[cfg(unix)]
fn signal_name(signal: i32) -> String {
    match signal {
        libc::SIGTERM => "SIGTERM".to_string(),
        libc::SIGKILL => "SIGKILL".to_string(),
        libc::SIGINT => "SIGINT".to_string(),
        libc::SIGHUP => "SIGHUP".to_string(),
        libc::SIGSEGV => "SIGSEGV".to_string(),
        libc::SIGABRT => "SIGABRT".to_string(),
        libc::SIGPIPE => "SIGPIPE".to_string(),
        n => format!("SIG({n})"),
    }
}

#[cfg(test)]
#[path = "child_tests.rs"]
mod tests;
