// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's side: start a helper, check its handshake, call it, kill
//! it, close it. Every way out reaps the child.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::marker::PhantomData;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::wire::{self, Frame, FrameRef, Incoming, PayloadError, ReadError};
use super::{Failure, Helper, Payload, Program};
use crate::best_effort::discard;

/// How long a helper has from its start to its `Hello`, unless the caller
/// says otherwise. A late `Hello` costs only waiting, while a timeout that
/// strikes a healthy helper fails what the caller started it for, so the
/// limit is generous: the first start of a freshly installed, signed
/// helper on macOS took about half a second.
pub const HELLO_LIMIT: Duration = Duration::from_secs(10);

/// The bytes of the helper's stderr an [`Ended`] keeps, unless the caller
/// says otherwise.
pub const STDERR_TAIL: usize = 16 * 1024;

/// The longest stderr line handed on in one piece. A longer one arrives
/// as several.
const STDERR_LINE: usize = 8 * 1024;

/// How often a wait for the child's exit looks again.
const EXIT_POLL: Duration = Duration::from_millis(5);

/// How long the end of a helper waits for the last of its stderr after
/// the child was reaped. The pipe closes with the child, unless a process
/// the helper's pipe ends leaked into still holds it.
const STDERR_DRAIN: Duration = Duration::from_millis(500);

/// What one start of a helper allows.
#[derive(Clone, Debug)]
pub struct Limits {
    /// From the spawn to the `Hello`.
    pub hello: Duration,
    /// The largest frame the helper may send; a longer one is refused
    /// before it is read.
    pub max_frame: u32,
    /// The largest answer payload the helper may send; a longer one is
    /// refused before it is read.
    pub max_payload: u64,
    /// The bytes of stderr an [`Ended`] keeps.
    pub stderr_tail: usize,
}

impl Limits {
    /// [`HELLO_LIMIT`] and [`STDERR_TAIL`] with the kind's frame and
    /// payload limits.
    pub fn new(max_frame: u32, max_payload: u64) -> Self {
        Self {
            hello: HELLO_LIMIT,
            max_frame,
            max_payload,
            stderr_tail: STDERR_TAIL,
        }
    }
}

/// How a helper process ended.
#[derive(Debug)]
pub struct Ended {
    pub status: ExitStatus,
    /// The end of what it wrote to stderr, at most [`Limits::stderr_tail`]
    /// bytes.
    pub stderr_tail: String,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("start the helper process")]
    Spawn(#[source] io::Error),
    #[error("the helper process sent no handshake in time")]
    HelloTimeout,
    /// The helper is not the one this app was built with.
    #[error("the helper process does not match this app: protocol {}, identity {identity}", .protocol.map_or_else(|| "unread".to_owned(), |protocol| protocol.to_string()))]
    Mismatch {
        protocol: Option<u32>,
        identity: String,
    },
    #[error("the helper process ended before its handshake ({})", .0.status)]
    Exited(Ended),
}

#[derive(Debug, thiserror::Error)]
pub enum CallError {
    /// The deadline passed; the helper was killed.
    #[error("the helper process did not answer in time")]
    TimedOut(Ended),
    /// A [`Killer`] stopped it.
    #[error("the helper process was stopped")]
    Killed(Ended),
    #[error("the helper process ended unexpectedly ({})", .0.status)]
    Crashed(Ended),
    /// It sent something that is not an answer; it was killed.
    #[error("the helper process broke the protocol: {0}")]
    Protocol(String, Ended),
    /// It could not serve the request and lives on.
    #[error(transparent)]
    Failed(Failure),
    /// The request's payload failed to read or ended before its length;
    /// the helper was killed.
    #[error("read the request's payload")]
    RequestPayload(#[source] io::Error),
    /// The answer's payload could not be written where the caller wanted
    /// it; the helper was killed.
    #[error("write the answer's payload")]
    AnswerPayload(#[source] io::Error),
}

/// The child and whether a [`Killer`] stopped it, shared by the
/// supervisor and its killers.
struct Shared {
    child: Mutex<Child>,
    killed: AtomicBool,
}

impl Shared {
    fn kill(&self) {
        let mut child = self
            .child
            .lock()
            .expect("no panic while the child is locked");
        // Once the child was reaped, `Child::kill` sends nothing, so a late
        // kill never reaches a process that reused its pid.
        discard(child.kill(), "a child that already exited needs no kill");
    }

    /// The child's status, once it exits before `deadline`. The lock is
    /// held for one `try_wait` at a time, so a [`Killer`] never waits for
    /// the child to exit by itself.
    fn wait_until(&self, deadline: Instant) -> Option<ExitStatus> {
        loop {
            let polled = self
                .child
                .lock()
                .expect("no panic while the child is locked")
                .try_wait();
            // `try_wait` fails only when the OS has no child to report on,
            // a case this module never creates; it counts as still running.
            if let Ok(Some(status)) = polled {
                return Some(status);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            std::thread::sleep(EXIT_POLL.min(deadline - now));
        }
    }

    fn kill_and_reap(&self) -> ExitStatus {
        self.kill();
        loop {
            if let Some(status) = self.wait_until(Instant::now() + Duration::from_secs(1)) {
                return status;
            }
        }
    }
}

/// Stops a helper from another thread, such as while a `call` blocks.
/// `Send + Sync` and cheap to clone.
#[derive(Clone)]
pub struct Killer(Arc<Shared>);

impl Killer {
    /// Kills the helper. A call that waits for it returns
    /// [`CallError::Killed`]. Once the helper was reaped, it does nothing.
    pub fn kill(&self) {
        self.0.killed.store(true, Ordering::SeqCst);
        self.0.kill();
    }
}

/// The app's handle on one running helper of kind `H`. One request is in
/// flight at a time. Dropping it kills and reaps the helper.
pub struct Supervisor<H: Helper> {
    shared: Arc<Shared>,
    pid: u32,
    /// `None` once the supervisor closes it, which asks the helper to end.
    stdin: Option<ChildStdin>,
    /// What the stdout thread read, or why it stopped. `None` once the
    /// supervisor stops reading, at its end.
    frames: Option<Receiver<Result<Incoming, ReadError>>>,
    stderr: StderrTail,
    /// Set when `close` ran, so the drop has nothing left to do.
    closed: bool,
    kind: PhantomData<fn() -> H>,
}

/// What came of waiting for the next item of the stream.
enum Next {
    Item(Incoming),
    /// Stdout ended or could not be read: the helper ended or is ending.
    Ended,
    /// The helper wrote something that is not a frame.
    Broken(ReadError),
    TimedOut,
}

impl<H: Helper> Supervisor<H> {
    /// Starts `program` and waits for its `Hello`, which must carry `H`'s
    /// protocol and the identity `expect`.
    ///
    /// `stderr_line`, when given, gets each line of the helper's stderr on
    /// the thread that reads it, so it must not block long. The tail for
    /// [`Ended`] is kept either way.
    ///
    /// On any error the child is killed and reaped.
    pub fn start(
        program: &Program,
        expect: &H::Identity,
        limits: Limits,
        stderr_line: Option<Box<dyn FnMut(String) + Send>>,
    ) -> Result<Self, StartError> {
        let started = Instant::now();
        let mut child = Command::new(&program.path)
            .args(&program.args)
            .env_clear()
            .envs(program.env.iter().map(|(name, value)| (name, value)))
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(StartError::Spawn)?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let pid = child.id();
        let shared = Arc::new(Shared {
            child: Mutex::new(child),
            killed: AtomicBool::new(false),
        });

        let threads = read_frames_in_background(stdout, &limits).and_then(|frames| {
            StderrTail::start(stderr, limits.stderr_tail, stderr_line).map(|tail| (frames, tail))
        });
        let (frames, stderr) = match threads {
            Ok(threads) => threads,
            Err(error) => {
                shared.kill_and_reap();
                return Err(StartError::Spawn(error));
            }
        };

        // From here on, an early return drops the supervisor, which kills
        // and reaps the child.
        let mut supervisor = Self {
            shared,
            pid,
            stdin: Some(stdin),
            frames: Some(frames),
            stderr,
            closed: false,
            kind: PhantomData,
        };
        let deadline = started + limits.hello;
        match supervisor.next(deadline) {
            Next::Item(Incoming::Frame(hello, _)) => match wire::check_hello::<H>(&hello, expect) {
                Ok(()) => Ok(supervisor),
                Err(mismatch) => Err(StartError::Mismatch {
                    protocol: mismatch.protocol,
                    identity: mismatch.identity,
                }),
            },
            Next::Item(Incoming::Piece(_)) => {
                unreachable!("the stdout thread reads no payload after the Hello")
            }
            Next::Broken(error) => Err(StartError::Mismatch {
                protocol: None,
                identity: error.to_string(),
            }),
            Next::Ended => match supervisor.shared.wait_until(deadline) {
                Some(status) => Err(StartError::Exited(supervisor.ended(status))),
                None => Err(StartError::HelloTimeout),
            },
            Next::TimedOut => Err(StartError::HelloTimeout),
        }
    }

    /// The helper's process id.
    pub fn id(&self) -> u32 {
        self.pid
    }

    /// Sends `request` with its `payload` and waits for its answer until
    /// `deadline`, when the helper is killed. The answer's payload is
    /// copied into `answer_payload` as it arrives, also for a failure. A
    /// helper may serve many calls.
    ///
    /// The write of the request is not bounded by the deadline: a helper
    /// reads its stdin all the time, so only a helper bug could block it.
    pub fn call(
        &mut self,
        request: &H::Request,
        mut payload: Payload<'_>,
        answer_payload: &mut dyn Write,
        deadline: Instant,
    ) -> Result<H::Answer, CallError> {
        match self.try_next() {
            None => {}
            Some(Next::Item(_)) => return Err(self.broken("a frame arrived outside a call")),
            Some(Next::Broken(error)) => return Err(self.broken(&error.to_string())),
            Some(Next::Ended | Next::TimedOut) => return Err(self.ending(deadline)),
        }

        let frame = match wire::encode(&FrameRef::<H>::Request(request)) {
            Ok(frame) => frame,
            Err(error) => return Err(self.broken(&format!("encode the request: {error}"))),
        };
        let stdin = self.stdin.as_mut().expect("stdin stays open until close");
        let sent = wire::write_frame(stdin, &frame)
            .map_err(PayloadError::Write)
            .and_then(|()| wire::write_payload(stdin, &mut payload.reader, payload.length))
            .and_then(|()| stdin.flush().map_err(PayloadError::Write));
        match sent {
            Ok(()) => {}
            Err(PayloadError::Read(error)) => {
                self.shared.kill_and_reap();
                return Err(CallError::RequestPayload(error));
            }
            // The helper's stdin is closed, so it ended or is ending.
            Err(PayloadError::Write(_)) => return Err(self.ending(deadline)),
        }

        let (frame, length) = match self.next(deadline) {
            Next::Item(Incoming::Frame(frame, length)) => (frame, length),
            Next::Item(Incoming::Piece(_)) => {
                unreachable!("a payload's pieces follow its frame and end before the next")
            }
            other => return Err(self.failed_wait(other, deadline)),
        };
        let mut left = length;
        while left > 0 {
            let piece = match self.next(deadline) {
                Next::Item(Incoming::Piece(piece)) => piece,
                Next::Item(Incoming::Frame(..)) => {
                    unreachable!("a payload's pieces follow its frame and end before the next")
                }
                other => return Err(self.failed_wait(other, deadline)),
            };
            if let Err(error) = answer_payload.write_all(&piece) {
                self.shared.kill_and_reap();
                return Err(CallError::AnswerPayload(error));
            }
            left -= piece.len() as u64;
        }

        match wire::decode::<H>(&frame) {
            Ok(Frame::Answer(Ok(answer))) => Ok(answer),
            Ok(Frame::Answer(Err(failure))) => Err(CallError::Failed(failure)),
            Ok(_) => Err(self.broken("a frame that is not an answer")),
            Err(error) => Err(self.broken(&format!("an undecodable answer: {error}"))),
        }
    }

    /// The error of a wait inside a call that brought no item.
    fn failed_wait(&self, next: Next, deadline: Instant) -> CallError {
        match next {
            Next::Item(_) => unreachable!("only a wait without an item fails"),
            Next::Ended => self.ending(deadline),
            Next::Broken(error) => self.broken(&error.to_string()),
            Next::TimedOut => {
                let status = self.shared.kill_and_reap();
                self.stopped_or(CallError::TimedOut, status)
            }
        }
    }

    /// A [`Killer`] for this helper, for another thread.
    pub fn killer(&self) -> Killer {
        Killer(Arc::clone(&self.shared))
    }

    /// Closes the helper's stdin, which asks it to end, waits up to `wait`
    /// for it to exit, then kills it. Always reaps.
    pub fn close(mut self, wait: Duration) -> Ended {
        self.closed = true;
        // A re-executed test binary may print after its last frame, so
        // stdout is not read any more.
        self.frames = None;
        self.stdin = None;
        let status = match self.shared.wait_until(Instant::now() + wait) {
            Some(status) => status,
            None => self.shared.kill_and_reap(),
        };
        self.ended(status)
    }

    fn next(&mut self, deadline: Instant) -> Next {
        let frames = self.frames.as_ref().expect("frames are read until close");
        let wait = deadline.saturating_duration_since(Instant::now());
        match frames.recv_timeout(wait) {
            Ok(read) => Self::classify(read),
            Err(RecvTimeoutError::Timeout) => Next::TimedOut,
            Err(RecvTimeoutError::Disconnected) => Next::Ended,
        }
    }

    /// The item or the end that arrived since the last call, if any.
    fn try_next(&mut self) -> Option<Next> {
        let frames = self.frames.as_ref().expect("frames are read until close");
        match frames.try_recv() {
            Ok(read) => Some(Self::classify(read)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Next::Ended),
        }
    }

    fn classify(read: Result<Incoming, ReadError>) -> Next {
        match read {
            Ok(item) => Next::Item(item),
            Err(ReadError::Ended | ReadError::Io(_)) => Next::Ended,
            Err(error) => Next::Broken(error),
        }
    }

    /// The helper's stdout ended: wait until `deadline` for it to exit,
    /// so the error carries its real status, such as the signal of a
    /// crash, and kill it at the deadline.
    fn ending(&self, deadline: Instant) -> CallError {
        match self.shared.wait_until(deadline) {
            Some(status) => self.stopped_or(CallError::Crashed, status),
            None => {
                let status = self.shared.kill_and_reap();
                self.stopped_or(CallError::TimedOut, status)
            }
        }
    }

    /// The helper sent something it should not have: kill it.
    fn broken(&self, reason: &str) -> CallError {
        let status = self.shared.kill_and_reap();
        CallError::Protocol(reason.to_owned(), self.ended(status))
    }

    /// `otherwise`, unless a [`Killer`] stopped the helper.
    fn stopped_or(&self, otherwise: fn(Ended) -> CallError, status: ExitStatus) -> CallError {
        let ended = self.ended(status);
        if self.shared.killed.load(Ordering::SeqCst) {
            CallError::Killed(ended)
        } else {
            otherwise(ended)
        }
    }

    fn ended(&self, status: ExitStatus) -> Ended {
        Ended {
            status,
            stderr_tail: self.stderr.collect(),
        }
    }
}

impl<H: Helper> Drop for Supervisor<H> {
    /// Kills and reaps the helper, as `close` with no wait does.
    fn drop(&mut self) {
        if self.closed {
            return;
        }
        self.frames = None;
        self.stdin = None;
        if self.shared.wait_until(Instant::now()).is_none() {
            self.shared.kill_and_reap();
        }
    }
}

/// Reads the helper's stdout on a thread of its own into a channel of
/// one: the magic, the `Hello`, then each answer frame followed by its
/// payload in pieces, so the app never holds a whole payload. The thread
/// ends when the supervisor stops reading, at the end of stdout and at the
/// first item it cannot read, so it never outlives the helper's stdout.
fn read_frames_in_background(
    stdout: impl Read + Send + 'static,
    limits: &Limits,
) -> io::Result<Receiver<Result<Incoming, ReadError>>> {
    let (max_frame, max_payload) = (limits.max_frame, limits.max_payload);
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("helper-stdout".to_owned())
        .spawn(move || {
            let mut stdout = BufReader::new(stdout);
            let hello = wire::skip_to_magic(&mut stdout)
                .and_then(|()| wire::read_frame(&mut stdout, max_frame))
                .map(|hello| Incoming::Frame(hello, 0));
            let mut handed_on = hello.is_ok();
            if sender.send(hello).is_err() {
                return;
            }
            while handed_on {
                let forwarded = wire::forward_frame_and_payload(
                    &mut stdout,
                    max_frame,
                    max_payload,
                    &mut |item| sender.send(Ok(item)).is_ok(),
                );
                handed_on = forwarded.unwrap_or_else(|error| {
                    discard(sender.send(Err(error)), "the supervisor may be gone");
                    false
                });
            }
        })?;
    Ok(receiver)
}

/// The end of a helper's stderr, kept by a thread that reads it, and the
/// signal that the thread is done.
struct StderrTail {
    tail: Arc<Mutex<String>>,
    done: Receiver<()>,
}

impl StderrTail {
    fn start(
        stderr: impl Read + Send + 'static,
        limit: usize,
        mut sink: Option<Box<dyn FnMut(String) + Send>>,
    ) -> io::Result<Self> {
        let tail = Arc::new(Mutex::new(String::new()));
        let (done_sender, done) = mpsc::channel();
        let kept = Arc::clone(&tail);
        std::thread::Builder::new()
            .name("helper-stderr".to_owned())
            .spawn(move || {
                // Dropped when the thread ends, which tells `collect`.
                let _done_sender = done_sender;
                let mut stderr = BufReader::new(stderr);
                loop {
                    let mut line = Vec::new();
                    match (&mut stderr)
                        .take(STDERR_LINE as u64)
                        .read_until(b'\n', &mut line)
                    {
                        Ok(0) | Err(_) => return,
                        Ok(_) => {}
                    }
                    let line = String::from_utf8_lossy(&line)
                        .trim_end_matches(['\n', '\r'])
                        .to_owned();
                    keep_tail(
                        &mut kept.lock().expect("no panic while the tail is locked"),
                        &line,
                        limit,
                    );
                    if let Some(sink) = sink.as_mut() {
                        sink(line);
                    }
                }
            })?;
        Ok(Self { tail, done })
    }

    /// The tail once the reading thread is done, or after
    /// [`STDERR_DRAIN`] when another process still holds the pipe.
    fn collect(&self) -> String {
        discard(
            self.done.recv_timeout(STDERR_DRAIN),
            "a pipe held past the drain gives the tail read so far",
        );
        self.tail
            .lock()
            .expect("no panic while the tail is locked")
            .clone()
    }
}

/// Appends `line` to `tail` and drops whole characters from its front
/// until it holds at most `limit` bytes.
pub(crate) fn keep_tail(tail: &mut String, line: &str, limit: usize) {
    tail.push_str(line);
    tail.push('\n');
    if tail.len() > limit {
        let mut cut = tail.len() - limit;
        while !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail.drain(..cut);
    }
}

#[cfg(test)]
#[path = "supervisor_tests.rs"]
mod tests;
