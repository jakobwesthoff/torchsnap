// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The helper's side: the whole `main` of a helper executable.

use std::io::{self, BufReader, BufWriter, Read, Write};
use std::process::ExitCode;
use std::sync::mpsc;

use super::wire::{self, Frame, FrameRef, Incoming};
use super::{Failure, Helper, Payload};
use crate::best_effort::discard;

/// The work of one helper kind, on the helper's side.
pub trait Serve<H: Helper> {
    fn identity(&self) -> H::Identity;
    /// Serves one request with its payload, which arrives as it is read
    /// and is empty when the request has none, and returns the answer with
    /// the answer's payload. What `handle` leaves of the request's payload
    /// is skipped. `&mut self`, so a helper that lives for many requests
    /// keeps its state across them.
    fn handle(
        &mut self,
        request: H::Request,
        payload: &mut dyn Read,
    ) -> Result<(H::Answer, Payload<'static>), Failure>;
}

/// The largest request frame a helper reads. The app is trusted; the limit
/// only keeps a broken length from allocating without bound. A request's
/// payload has no limit, as it arrives in pieces.
const REQUEST_LIMIT: u32 = 512 * 1024 * 1024;

/// How a helper exits when it stops on its own: its stdin ended, which is
/// how the app closes it.
const EXIT_CLOSED: u8 = 0;
/// A frame it could not read or write. The app sees the exit as a crash
/// and keeps the stderr line that says why.
const EXIT_BROKEN: u8 = 2;
/// A panic, as Rust's own exit code for one.
const EXIT_PANIC: i32 = 101;

/// Runs a helper: writes the magic and `Hello`, then answers each request
/// until stdin ends. Returns only when a frame could not be read or
/// written; the end of stdin exits the process at once, also while
/// `handle` runs.
pub fn serve<H: Helper>(server: impl Serve<H>) -> ExitCode {
    ExitCode::from(run::<H>(server))
}

fn run<H: Helper>(mut server: impl Serve<H>) -> u8 {
    // A panic ends the process right after its message reaches stderr, so
    // the app reads it as a crash and nothing else writes to stdout after
    // it, such as a test harness that would catch the unwind.
    std::panic::set_hook(Box::new(|info| {
        report(&info.to_string());
        std::process::exit(EXIT_PANIC);
    }));

    let requests = read_requests_in_background();

    let mut out = BufWriter::new(io::stdout().lock());
    let hello = FrameRef::<H>::Hello {
        protocol: H::PROTOCOL,
        identity: &server.identity(),
    };
    if let Err(reason) = out
        .write_all(&wire::MAGIC)
        .map_err(|error| error.to_string())
        .and_then(|()| write_hello(&mut out, &hello))
    {
        report(&format!("write the handshake: {reason}"));
        return EXIT_BROKEN;
    }

    // The reader thread exits the process when stdin ends, so the channel
    // stays open for as long as this loop runs.
    while let Ok(item) = requests.recv() {
        let Incoming::Frame(frame, length) = item else {
            unreachable!("a payload's pieces follow its frame and end before the next")
        };
        let request = match wire::decode::<H>(&frame) {
            Ok(Frame::Request(request)) => request,
            Ok(_) => {
                report("a frame that is not a request");
                return EXIT_BROKEN;
            }
            Err(error) => {
                report(&format!("decode a request: {error}"));
                return EXIT_BROKEN;
            }
        };
        let mut payload = Pieces {
            items: &requests,
            left: length,
            piece: io::Cursor::new(Vec::new()),
        };
        let handled = server.handle(request, &mut payload);
        // The next frame starts after this payload's last byte.
        io::copy(&mut payload, &mut io::sink()).expect("reading the pieces cannot fail");
        let (answer, answer_payload) = match handled {
            Ok((answer, answer_payload)) => (Ok(answer), answer_payload),
            Err(failure) => (Err(failure), Payload::empty()),
        };
        if let Err(reason) = write(&mut out, &FrameRef::<H>::Answer(&answer), answer_payload) {
            report(&format!("write an answer: {reason}"));
            return EXIT_BROKEN;
        }
    }
    EXIT_BROKEN
}

/// Reads request frames and their payloads in pieces from stdin on a
/// thread of its own, so the helper notices the end of stdin while
/// `handle` runs, once it has taken the payload, and exits the process
/// there.
fn read_requests_in_background() -> mpsc::Receiver<Incoming> {
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("helper-stdin".to_owned())
        .spawn(move || {
            let mut stdin = BufReader::new(io::stdin().lock());
            loop {
                match wire::forward_frame_and_payload(
                    &mut stdin,
                    REQUEST_LIMIT,
                    u64::MAX,
                    &mut |item| sender.send(item).is_ok(),
                ) {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(wire::ReadError::Ended) => std::process::exit(i32::from(EXIT_CLOSED)),
                    Err(error) => {
                        report(&format!("read a request: {error}"));
                        std::process::exit(i32::from(EXIT_BROKEN));
                    }
                }
            }
        })
        .expect("a fresh helper process can start its one reader thread");
    receiver
}

fn write_hello<H: Helper>(out: &mut impl Write, hello: &FrameRef<'_, H>) -> Result<(), String> {
    let frame = wire::encode(hello).map_err(|error| error.to_string())?;
    wire::write_frame(out, &frame)
        .and_then(|()| out.flush())
        .map_err(|error| error.to_string())
}

/// A request's payload as `handle` reads it: the pieces the stdin thread
/// sends, `left` bytes of them still to come.
struct Pieces<'a> {
    items: &'a mpsc::Receiver<Incoming>,
    left: u64,
    piece: io::Cursor<Vec<u8>>,
}

impl Read for Pieces<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.piece.position() == self.piece.get_ref().len() as u64 && self.left > 0 {
            // The stdin thread exits the process when stdin ends, so the
            // channel holds the rest of the payload.
            let Ok(Incoming::Piece(piece)) = self.items.recv() else {
                unreachable!("a payload's pieces follow its frame and end before the next")
            };
            self.left -= piece.len() as u64;
            self.piece = io::Cursor::new(piece);
        }
        self.piece.read(buffer)
    }
}

fn write<H: Helper>(
    out: &mut impl Write,
    answer: &FrameRef<'_, H>,
    mut payload: Payload<'_>,
) -> Result<(), String> {
    let frame = wire::encode(answer).map_err(|error| error.to_string())?;
    wire::write_frame(out, &frame)
        .map_err(|error| error.to_string())
        .and_then(|()| {
            wire::write_payload(out, &mut payload.reader, payload.length).map_err(|error| {
                match error {
                    wire::PayloadError::Read(error) | wire::PayloadError::Write(error) => {
                        error.to_string()
                    }
                }
            })
        })
        .and_then(|()| out.flush().map_err(|error| error.to_string()))
}

/// A line on stderr, the helper's channel for diagnostics.
fn report(text: &str) {
    discard(
        writeln!(io::stderr(), "{text}"),
        "stderr is the last channel the helper has",
    );
}

/// Set by `Program::test_binary` for the test that serves as a helper.
#[cfg(any(test, feature = "test-support"))]
pub(crate) const TEST_ENTRY_VARIABLE: &str = "TORCHSNAP_HELPER_TEST_ENTRY";

/// The body of a test that is a helper when a test re-executes its binary
/// through [`Program::test_binary`](super::Program::test_binary): it
/// serves the server `make` builds and exits the process, so libtest
/// writes nothing after the last frame. Run as an ordinary test, it
/// returns at once.
#[cfg(any(test, feature = "test-support"))]
pub fn serve_test_entry<H: Helper, S: Serve<H>>(make: impl FnOnce() -> S) {
    if std::env::var_os(TEST_ENTRY_VARIABLE).is_none() {
        return;
    }
    without_core_dumps();
    std::process::exit(i32::from(run::<H>(make())));
}

/// Lets this process leave no core dump, for the child of a test that
/// aborts on purpose. The dump of a debug binary takes many megabytes and
/// up to a second where the system keeps dumps (systemd-coredump on Linux),
/// and no test reads one.
#[cfg(any(test, feature = "test-support"))]
pub fn without_core_dumps() {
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
