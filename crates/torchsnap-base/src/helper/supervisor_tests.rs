// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The supervisor against real helper processes: this test binary,
//! re-executed with one of the entry tests below, serves the toy kind
//! [`Echo`]. No test sleeps; a deadline is the only timer.

use std::io::Cursor;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::*;
use crate::helper::{Serve, serve_test_entry};

// =========================================================
// The toy kind
// =========================================================

struct Echo;

impl Helper for Echo {
    const NAME: &'static str = "echo";
    const PROTOCOL: u32 = 1;
    type Identity = String;
    type Request = EchoRequest;
    type Answer = String;
}

/// [`Echo`] one protocol later.
struct EchoNext;

impl Helper for EchoNext {
    const NAME: &'static str = "echo";
    const PROTOCOL: u32 = 2;
    type Identity = String;
    type Request = EchoRequest;
    type Answer = String;
}

#[derive(Serialize, Deserialize)]
enum EchoRequest {
    /// Answers the text.
    Echo(String),
    /// Answers how many times it was asked, which is state kept between
    /// calls.
    Count,
    /// Writes the text to stderr, then answers.
    Stderr(String),
    /// Writes the text to stderr, then blocks for good.
    Block(String),
    /// Writes "aborting" to stderr, then aborts.
    Abort,
    Panic,
    /// Writes a frame that is no answer straight to stdout, then answers.
    Garbage,
    /// Answers this many bytes of text.
    Large(usize),
    /// Answers the names of its environment variables, sorted.
    Environment,
    /// Fails with code 7.
    Refuse,
    /// Answers the length of the request's payload, with that payload
    /// reversed as the answer's payload.
    Reverse,
    /// Writes an answer that announces a payload of 100 bytes, sends 10 of
    /// them, then blocks for good.
    StallInPayload,
}

/// The identity the echo helper sends: `TORCHSNAP_ECHO_IDENTITY`, or
/// `echo` without it. `{pid}` in it becomes the helper's process id, so a
/// test can check that the helper of a refused start was reaped.
const IDENTITY_VARIABLE: &str = "TORCHSNAP_ECHO_IDENTITY";

#[derive(Default)]
struct EchoServer {
    count: u32,
}

impl<H: Helper<Identity = String, Request = EchoRequest, Answer = String>> Serve<H> for EchoServer {
    fn identity(&self) -> String {
        std::env::var(IDENTITY_VARIABLE)
            .unwrap_or_else(|_| "echo".to_owned())
            .replace("{pid}", &std::process::id().to_string())
    }

    fn handle(
        &mut self,
        request: EchoRequest,
        payload: &mut dyn Read,
    ) -> Result<(String, Payload<'static>), Failure> {
        let text = match request {
            EchoRequest::Reverse => {
                let mut reversed = Vec::new();
                payload
                    .read_to_end(&mut reversed)
                    .expect("the request's payload reads");
                reversed.reverse();
                let length = reversed.len() as u64;
                return Ok((
                    length.to_string(),
                    Payload::new(Cursor::new(reversed), length),
                ));
            }
            EchoRequest::StallInPayload => {
                write_part_of_a_payload();
                loop {
                    std::thread::park();
                }
            }
            other => self.answer(other)?,
        };
        Ok((text, Payload::empty()))
    }
}

impl EchoServer {
    /// The answers that carry no payload.
    fn answer(&mut self, request: EchoRequest) -> Result<String, Failure> {
        match request {
            EchoRequest::Echo(text) => Ok(text),
            EchoRequest::Count => {
                self.count += 1;
                Ok(self.count.to_string())
            }
            EchoRequest::Stderr(text) => {
                to_stderr(&text);
                Ok("written".to_owned())
            }
            EchoRequest::Block(text) => {
                to_stderr(&text);
                loop {
                    std::thread::park();
                }
            }
            EchoRequest::Abort => {
                to_stderr("aborting");
                std::process::abort();
            }
            EchoRequest::Panic => panic!("a deliberate panic"),
            EchoRequest::Garbage => {
                let mut stdout = std::io::stdout().lock();
                wire::write_frame(&mut stdout, &[0xff, 0xff, 0xff])
                    .and_then(|()| stdout.write_all(&0u64.to_le_bytes()))
                    .and_then(|()| stdout.flush())
                    .expect("stdout is the supervisor's pipe");
                Ok("after the garbage".to_owned())
            }
            EchoRequest::Large(bytes) => Ok("x".repeat(bytes)),
            EchoRequest::Environment => {
                let mut names: Vec<String> = std::env::vars_os()
                    .map(|(name, _)| name.to_string_lossy().into_owned())
                    .collect();
                names.sort();
                Ok(names.join(","))
            }
            EchoRequest::Refuse => Err(Failure {
                code: 7,
                text: "refused".to_owned(),
                cause: None,
            }),
            EchoRequest::Reverse | EchoRequest::StallInPayload => {
                unreachable!("`handle` answers these")
            }
        }
    }
}

/// An answer frame, then a payload section that announces 100 bytes and
/// holds 10.
fn write_part_of_a_payload() {
    let answer: Result<String, Failure> = Ok("partial".to_owned());
    let frame = wire::encode(&FrameRef::<Echo>::Answer(&answer)).expect("an answer encodes");
    let mut stdout = std::io::stdout().lock();
    wire::write_frame(&mut stdout, &frame)
        .and_then(|()| stdout.write_all(&100u64.to_le_bytes()))
        .and_then(|()| stdout.write_all(&[b'p'; 10]))
        .and_then(|()| stdout.flush())
        .expect("stdout is the supervisor's pipe");
}

fn to_stderr(text: &str) {
    writeln!(std::io::stderr(), "{text}").expect("stderr is the supervisor's pipe");
}

#[test]
fn echo_entry() {
    serve_test_entry::<Echo, _>(EchoServer::default);
}

#[test]
fn echo_next_entry() {
    serve_test_entry::<EchoNext, _>(EchoServer::default);
}

/// Sends its handshake, then neither reads stdin nor exits.
#[test]
fn stubborn_entry() {
    if std::env::var_os(crate::helper::serve::TEST_ENTRY_VARIABLE).is_none() {
        return;
    }
    let hello = wire::encode(&FrameRef::<Echo>::Hello {
        protocol: Echo::PROTOCOL,
        identity: &"echo".to_owned(),
    })
    .expect("a hello encodes");
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(&wire::MAGIC).expect("stdout is a pipe");
    wire::write_frame(&mut stdout, &hello).expect("stdout is a pipe");
    stdout.flush().expect("stdout is a pipe");
    loop {
        std::thread::park();
    }
}

/// Sends nothing and blocks.
#[test]
fn silent_entry() {
    if std::env::var_os(crate::helper::serve::TEST_ENTRY_VARIABLE).is_none() {
        return;
    }
    loop {
        std::thread::park();
    }
}

/// Writes a line to stderr and exits with code 3 before any handshake.
#[test]
fn early_exit_entry() {
    if std::env::var_os(crate::helper::serve::TEST_ENTRY_VARIABLE).is_none() {
        return;
    }
    to_stderr("cannot start");
    std::process::exit(3);
}

// =========================================================
// Helpers of the tests
// =========================================================

const ENTRY: &str = "helper::supervisor::tests::echo_entry";

fn program(entry: &str) -> Program {
    Program::test_binary(&format!("helper::supervisor::tests::{entry}"), &[])
}

fn limits() -> Limits {
    Limits::new(1024 * 1024, 4 * 1024 * 1024)
}

/// A call without payloads, as most tests make.
trait Ask {
    fn ask(&mut self, request: &EchoRequest, deadline: Instant) -> Result<String, CallError>;
}

impl Ask for Supervisor<Echo> {
    fn ask(&mut self, request: &EchoRequest, deadline: Instant) -> Result<String, CallError> {
        self.call(request, Payload::empty(), &mut io::sink(), deadline)
    }
}

fn start_echo() -> Supervisor<Echo> {
    Supervisor::start(
        &Program::test_binary(ENTRY, &[]),
        &"echo".to_owned(),
        limits(),
        None,
    )
    .expect("the echo helper starts")
}

/// A deadline far enough out that no healthy call reaches it.
fn generous() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

/// Whether no process has the id `pid`, as for a reaped child.
#[cfg(unix)]
fn is_gone(pid: u32) -> bool {
    let pid = libc::pid_t::try_from(pid).expect("a pid fits pid_t");
    // SAFETY: signal 0 only checks that the process exists.
    let result = unsafe { libc::kill(pid, 0) };
    result == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[cfg(unix)]
fn signal_of(ended: &Ended) -> Option<i32> {
    std::os::unix::process::ExitStatusExt::signal(&ended.status)
}

// =========================================================
// Start and handshake
// =========================================================

#[test]
fn a_helper_with_the_expected_protocol_and_identity_starts() {
    let supervisor = start_echo();

    let ended = supervisor.close(Duration::from_secs(10));

    assert!(ended.status.success(), "{ended:?}");
}

#[test]
fn another_identity_fails_the_start_and_the_helper_is_reaped() {
    let program = Program::test_binary(ENTRY, &[(IDENTITY_VARIABLE, "other-{pid}")]);

    let error = Supervisor::<Echo>::start(&program, &"echo".to_owned(), limits(), None)
        .err()
        .expect("the identity differs");

    let StartError::Mismatch { protocol, identity } = error else {
        panic!("{error:?}");
    };
    assert_eq!(protocol, Some(1));
    assert!(identity.starts_with("\"other-"), "{identity}");
    #[cfg(unix)]
    {
        let pid: u32 = identity
            .trim_start_matches("\"other-")
            .split('"')
            .next()
            .and_then(|pid| pid.parse().ok())
            .expect("the identity names the pid");
        assert!(is_gone(pid), "the helper {pid} is reaped");
    }
}

#[test]
fn another_protocol_fails_the_start() {
    let error = Supervisor::<Echo>::start(
        &program("echo_next_entry"),
        &"echo".to_owned(),
        limits(),
        None,
    )
    .err()
    .expect("the protocol differs");

    assert!(
        matches!(
            error,
            StartError::Mismatch {
                protocol: Some(2),
                ..
            }
        ),
        "{error:?}"
    );
}

#[test]
fn a_helper_without_a_handshake_fails_at_the_hello_limit() {
    let limits = Limits {
        hello: Duration::from_millis(200),
        ..limits()
    };

    let error =
        Supervisor::<Echo>::start(&program("silent_entry"), &"echo".to_owned(), limits, None)
            .err()
            .expect("no hello");

    assert!(matches!(error, StartError::HelloTimeout), "{error:?}");
}

#[test]
fn a_helper_that_exits_before_its_handshake_reports_its_status_and_stderr() {
    let error = Supervisor::<Echo>::start(
        &program("early_exit_entry"),
        &"echo".to_owned(),
        limits(),
        None,
    )
    .err()
    .expect("it exits");

    let StartError::Exited(ended) = error else {
        panic!("{error:?}");
    };
    assert_eq!(ended.status.code(), Some(3));
    assert_eq!(ended.stderr_tail, "cannot start\n");
}

#[test]
fn a_program_that_does_not_exist_fails_to_spawn() {
    let missing = Program::at("/nonexistent/torchsnap-helper-echo");

    let error = Supervisor::<Echo>::start(&missing, &"echo".to_owned(), limits(), None)
        .err()
        .expect("nothing to start");

    assert!(matches!(error, StartError::Spawn(_)), "{error:?}");
}

// =========================================================
// Calls
// =========================================================

#[test]
fn several_calls_answer_in_order_and_the_helper_keeps_its_state() {
    let mut supervisor = start_echo();

    let answers: Vec<String> = [
        EchoRequest::Count,
        EchoRequest::Echo("between".to_owned()),
        EchoRequest::Count,
        EchoRequest::Count,
    ]
    .iter()
    .map(|request| supervisor.ask(request, generous()).expect("an answer"))
    .collect();

    assert_eq!(answers, ["1", "between", "2", "3"]);
}

#[test]
fn stderr_lines_reach_the_sink_and_the_tail() {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink_lines = Arc::clone(&lines);
    let mut supervisor = Supervisor::<Echo>::start(
        &Program::test_binary(ENTRY, &[]),
        &"echo".to_owned(),
        limits(),
        Some(Box::new(move |line| {
            sink_lines.lock().expect("lines").push(line);
        })),
    )
    .expect("starts");

    supervisor
        .ask(&EchoRequest::Stderr("first line".to_owned()), generous())
        .expect("written");
    supervisor
        .ask(&EchoRequest::Stderr("second line".to_owned()), generous())
        .expect("written");
    let ended = supervisor.close(Duration::from_secs(10));

    assert_eq!(*lines.lock().expect("lines"), ["first line", "second line"]);
    assert_eq!(ended.stderr_tail, "first line\nsecond line\n");
}

#[test]
fn a_failure_of_the_helper_is_returned_and_the_helper_serves_on() {
    let mut supervisor = start_echo();

    let error = supervisor
        .ask(&EchoRequest::Refuse, generous())
        .expect_err("refused");
    let after = supervisor
        .ask(&EchoRequest::Echo("still here".to_owned()), generous())
        .expect("serves on");

    assert!(
        matches!(&error, CallError::Failed(Failure { code: 7, text, .. }) if text == "refused"),
        "{error:?}"
    );
    assert_eq!(after, "still here");
}

#[test]
fn a_blocked_helper_is_killed_and_reaped_at_the_deadline() {
    let mut supervisor = start_echo();

    let error = supervisor
        .ask(
            &EchoRequest::Block("blocking".to_owned()),
            Instant::now() + Duration::from_millis(300),
        )
        .expect_err("it blocks");

    let CallError::TimedOut(ended) = error else {
        panic!("{error:?}");
    };
    assert!(!ended.status.success(), "the helper was killed");
    #[cfg(unix)]
    {
        assert_eq!(signal_of(&ended), Some(libc::SIGKILL));
        assert!(is_gone(supervisor.id()), "no zombie is left");
    }
}

#[test]
fn an_aborting_helper_is_a_crash_with_its_signal_and_stderr() {
    let mut supervisor = start_echo();

    let error = supervisor
        .ask(&EchoRequest::Abort, generous())
        .expect_err("it aborts");

    let CallError::Crashed(ended) = error else {
        panic!("{error:?}");
    };
    #[cfg(unix)]
    assert_eq!(signal_of(&ended), Some(libc::SIGABRT));
    assert!(ended.stderr_tail.contains("aborting"), "{ended:?}");
}

#[test]
fn a_panicking_helper_is_a_crash_with_the_panic_message() {
    let mut supervisor = start_echo();

    let error = supervisor
        .ask(&EchoRequest::Panic, generous())
        .expect_err("it panics");

    let CallError::Crashed(ended) = error else {
        panic!("{error:?}");
    };
    assert_eq!(ended.status.code(), Some(101));
    assert!(
        ended.stderr_tail.contains("a deliberate panic"),
        "{ended:?}"
    );
}

#[test]
fn a_frame_that_is_no_answer_breaks_the_protocol() {
    let mut supervisor = start_echo();

    let error = supervisor
        .ask(&EchoRequest::Garbage, generous())
        .expect_err("garbage first");

    assert!(matches!(error, CallError::Protocol(..)), "{error:?}");
}

#[test]
fn an_answer_over_the_frame_limit_breaks_the_protocol() {
    let mut supervisor = Supervisor::<Echo>::start(
        &Program::test_binary(ENTRY, &[]),
        &"echo".to_owned(),
        Limits::new(64 * 1024, 64 * 1024),
        None,
    )
    .expect("starts");

    let error = supervisor
        .ask(&EchoRequest::Large(64 * 1024 + 1), generous())
        .expect_err("too large");

    let CallError::Protocol(reason, _) = error else {
        panic!("{error:?}");
    };
    assert!(reason.contains("over the limit"), "{reason}");
}

/// A frame that waits when a call begins answers no request of it, so the
/// call reports it instead of taking it as its answer. The frame is put
/// into the channel by hand: a helper cannot time a second answer so
/// that the reader thread has queued it before the next call looks.
#[test]
fn a_frame_that_arrived_outside_a_call_fails_the_next_call() {
    let mut supervisor = start_echo();
    let (sender, frames) = mpsc::sync_channel(1);
    sender
        .send(Ok(Incoming::Frame(b"unasked".to_vec(), 0)))
        .expect("the channel is empty");
    supervisor.frames = Some(frames);

    let error = supervisor
        .ask(&EchoRequest::Echo("asked".to_owned()), generous())
        .expect_err("a frame was waiting");

    let CallError::Protocol(reason, _) = error else {
        panic!("{error:?}");
    };
    assert_eq!(reason, "a frame arrived outside a call");
}

/// A piece of a payload that waits when a call begins is broken protocol
/// like any other item there.
#[test]
fn a_payload_piece_that_arrived_outside_a_call_fails_the_next_call() {
    let mut supervisor = start_echo();
    let (sender, frames) = mpsc::sync_channel(1);
    sender
        .send(Ok(Incoming::Piece(b"unasked".to_vec())))
        .expect("the channel is empty");
    supervisor.frames = Some(frames);

    let error = supervisor
        .ask(&EchoRequest::Echo("asked".to_owned()), generous())
        .expect_err("a piece was waiting");

    assert!(matches!(error, CallError::Protocol(..)), "{error:?}");
}

// =========================================================
// Payloads
// =========================================================

/// Larger than one piece each way, so both copies loop.
#[test]
fn a_payload_goes_to_the_helper_and_its_answer_payload_into_the_sink() {
    let mut supervisor = start_echo();
    let sent: Vec<u8> = (0..wire::PAYLOAD_PIECE * 3 + 7).map(|i| i as u8).collect();
    let mut received = Vec::new();

    let answer = supervisor
        .call(
            &EchoRequest::Reverse,
            Payload::new(sent.as_slice(), sent.len() as u64),
            &mut received,
            generous(),
        )
        .expect("an answer");

    assert_eq!(answer, sent.len().to_string());
    let mut reversed = sent;
    reversed.reverse();
    assert_eq!(received, reversed);
}

/// `Echo` reads none of its payload, so the helper skips it all before it
/// reads the next request.
#[test]
fn a_payload_the_helper_leaves_unread_is_skipped() {
    let mut supervisor = start_echo();
    let unread = vec![b'u'; wire::PAYLOAD_PIECE * 2 + 3];

    let first = supervisor.call(
        &EchoRequest::Echo("first".to_owned()),
        Payload::new(unread.as_slice(), unread.len() as u64),
        &mut io::sink(),
        generous(),
    );
    let second = supervisor.ask(&EchoRequest::Echo("second".to_owned()), generous());

    assert_eq!(first.expect("an answer"), "first");
    assert_eq!(second.expect("an answer"), "second");
}

#[test]
fn a_payload_source_that_ends_early_fails_the_call_and_the_helper_is_reaped() {
    let mut supervisor = start_echo();
    // Only the Unix check below can tell whether the helper was reaped.
    #[cfg(unix)]
    let pid = supervisor.id();

    let error = supervisor
        .call(
            &EchoRequest::Reverse,
            Payload::new(b"four".as_slice(), 10),
            &mut io::sink(),
            generous(),
        )
        .expect_err("the source is short");

    let CallError::RequestPayload(source) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(source.kind(), io::ErrorKind::UnexpectedEof);
    #[cfg(unix)]
    assert!(is_gone(pid), "the helper {pid} is reaped");
}

/// A sink that takes nothing, as a full disk does.
struct FullDisk;

impl Write for FullDisk {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("no space left"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_sink_that_fails_fails_the_call_and_the_helper_is_reaped() {
    let mut supervisor = start_echo();
    // Only the Unix check below can tell whether the helper was reaped.
    #[cfg(unix)]
    let pid = supervisor.id();

    let error = supervisor
        .call(
            &EchoRequest::Reverse,
            Payload::new(b"payload".as_slice(), 7),
            &mut FullDisk,
            generous(),
        )
        .expect_err("the sink fails");

    let CallError::AnswerPayload(sink) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(sink.to_string(), "no space left");
    #[cfg(unix)]
    assert!(is_gone(pid), "the helper {pid} is reaped");
}

#[test]
fn the_deadline_also_holds_inside_an_answer_payload() {
    let mut supervisor = start_echo();

    let error = supervisor
        .ask(
            &EchoRequest::StallInPayload,
            Instant::now() + Duration::from_millis(300),
        )
        .expect_err("it stalls");

    let CallError::TimedOut(ended) = error else {
        panic!("{error:?}");
    };
    assert!(!ended.status.success(), "the helper was killed");
    #[cfg(unix)]
    {
        assert_eq!(signal_of(&ended), Some(libc::SIGKILL));
        assert!(is_gone(supervisor.id()), "no zombie is left");
    }
}

#[test]
fn the_environment_arrives_cleared() {
    let mut supervisor = start_echo();

    let names = supervisor
        .ask(&EchoRequest::Environment, generous())
        .expect("the names");
    // macOS puts `__CF_USER_TEXT_ENCODING` into the environment of a
    // process started with an empty one, so the helper sees it although
    // the supervisor passed nothing of the sort.
    let names = names
        .split(',')
        .filter(|name| *name != "__CF_USER_TEXT_ENCODING")
        .collect::<Vec<_>>()
        .join(",");

    let mut expected = vec![crate::helper::serve::TEST_ENTRY_VARIABLE.to_owned()];
    if std::env::var_os("LLVM_PROFILE_FILE").is_some() {
        expected.push("LLVM_PROFILE_FILE".to_owned());
    }
    expected.sort();
    assert_eq!(names, expected.join(","));
}

// =========================================================
// Killing and closing
// =========================================================

#[test]
fn a_killer_on_another_thread_stops_a_blocked_call() {
    let killer: Arc<OnceLock<Killer>> = Arc::new(OnceLock::new());
    let sink_killer = Arc::clone(&killer);
    let mut supervisor = Supervisor::<Echo>::start(
        &Program::test_binary(ENTRY, &[]),
        &"echo".to_owned(),
        limits(),
        // The helper writes the line once it blocks, and the stderr thread
        // kills it from there.
        Some(Box::new(move |line| {
            if line == "blocking" {
                sink_killer.get().expect("set before the call").kill();
            }
        })),
    )
    .expect("starts");
    assert!(killer.set(supervisor.killer()).is_ok(), "set once");

    let error = supervisor
        .ask(&EchoRequest::Block("blocking".to_owned()), generous())
        .expect_err("killed");

    assert!(matches!(error, CallError::Killed(_)), "{error:?}");
}

#[test]
fn a_killer_after_close_does_nothing() {
    let supervisor = start_echo();
    let killer = supervisor.killer();
    let ended = supervisor.close(Duration::from_secs(10));

    killer.kill();

    assert!(ended.status.success(), "{ended:?}");
}

#[test]
fn close_waits_for_a_helper_that_ends_on_its_own() {
    let mut supervisor = start_echo();
    supervisor
        .ask(&EchoRequest::Echo("work".to_owned()), generous())
        .expect("an answer");

    let ended = supervisor.close(Duration::from_secs(10));

    assert_eq!(ended.status.code(), Some(0));
}

#[test]
fn close_kills_a_helper_that_does_not_end_within_the_wait() {
    let supervisor = Supervisor::<Echo>::start(
        &program("stubborn_entry"),
        &"echo".to_owned(),
        limits(),
        None,
    )
    .expect("starts");

    let ended = supervisor.close(Duration::from_millis(100));

    assert!(!ended.status.success(), "{ended:?}");
    #[cfg(unix)]
    assert_eq!(signal_of(&ended), Some(libc::SIGKILL));
}

#[test]
fn dropping_a_supervisor_kills_and_reaps_the_helper() {
    let supervisor = Supervisor::<Echo>::start(
        &program("stubborn_entry"),
        &"echo".to_owned(),
        limits(),
        None,
    )
    .expect("starts");
    let pid = supervisor.id();

    drop(supervisor);

    #[cfg(unix)]
    assert!(is_gone(pid), "the helper {pid} is reaped");
    #[cfg(not(unix))]
    assert_ne!(pid, 0);
}

/// The end of stdin ends the helper also while it works on a request, as
/// when the app dies during a call.
#[test]
fn the_helper_exits_when_its_stdin_closes_while_a_request_blocks() {
    let mut child = Command::new(std::env::current_exe().expect("the test binary"))
        .args([ENTRY, "--exact", "--nocapture", "--test-threads=1"])
        .env(crate::helper::serve::TEST_ENTRY_VARIABLE, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the helper starts");
    let mut stdin = child.stdin.take().expect("piped");
    let request = wire::encode(&FrameRef::<Echo>::Request(&EchoRequest::Block(
        "blocking".to_owned(),
    )))
    .expect("encodes");
    wire::write_frame(&mut stdin, &request)
        .and_then(|()| stdin.write_all(&0u64.to_le_bytes()))
        .and_then(|()| stdin.flush())
        .expect("the helper reads");
    let mut stderr = BufReader::new(child.stderr.take().expect("piped"));
    let mut line = String::new();
    while line.trim_end() != "blocking" {
        line.clear();
        assert_ne!(
            stderr.read_line(&mut line).expect("stderr reads"),
            0,
            "the helper ended before it blocked"
        );
    }

    drop(stdin);
    let status = child.wait().expect("the helper exits");

    assert_eq!(status.code(), Some(0));
}

// =========================================================
// The stderr tail
// =========================================================

#[test]
fn the_tail_keeps_the_last_bytes_within_its_limit() {
    let mut tail = String::new();
    for line in ["one", "two", "three"] {
        keep_tail(&mut tail, line, 8);
    }

    assert_eq!(tail, "o\nthree\n");
}

#[test]
fn the_tail_cuts_at_a_character_boundary() {
    let mut tail = String::new();
    // Seven bytes over a limit of four: a cut of three bytes would split
    // `ö`, so the cut moves past it.
    keep_tail(&mut tail, "äöü", 4);

    assert_eq!(tail, "ü\n");
}
