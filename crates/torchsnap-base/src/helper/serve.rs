// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The helper's side: the whole `main` of a helper executable.

use std::io::{self, BufReader, BufWriter, Write};
use std::process::ExitCode;
use std::sync::mpsc;

use super::wire::{self, Frame, FrameRef};
use super::{Failure, Helper};
use crate::best_effort::discard;

/// The work of one helper kind, on the helper's side.
pub trait Serve<H: Helper> {
    fn identity(&self) -> H::Identity;
    /// Serves one request. `&mut self`, so a helper that lives for many
    /// requests keeps its state across them.
    fn handle(&mut self, request: H::Request) -> Result<H::Answer, Failure>;
}

/// The largest request a helper reads. The app is trusted; the limit only
/// keeps a broken length from allocating without bound.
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
        .and_then(|()| write(&mut out, &hello))
    {
        report(&format!("write the handshake: {reason}"));
        return EXIT_BROKEN;
    }

    // The reader thread exits the process when stdin ends, so the channel
    // stays open for as long as this loop runs.
    while let Ok(payload) = requests.recv() {
        let request = match wire::decode::<H>(&payload) {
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
        let answer = server.handle(request);
        if let Err(reason) = write(&mut out, &FrameRef::<H>::Answer(&answer)) {
            report(&format!("write an answer: {reason}"));
            return EXIT_BROKEN;
        }
    }
    EXIT_BROKEN
}

/// Reads request frames from stdin on a thread of its own, so the helper
/// notices the end of stdin while `handle` runs, and exits the process
/// there.
fn read_requests_in_background() -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("helper-stdin".to_owned())
        .spawn(move || {
            let mut stdin = BufReader::new(io::stdin().lock());
            loop {
                match wire::read_frame(&mut stdin, REQUEST_LIMIT) {
                    Ok(payload) => {
                        if sender.send(payload).is_err() {
                            return;
                        }
                    }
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

fn write<H: Helper>(out: &mut impl Write, frame: &FrameRef<'_, H>) -> Result<(), String> {
    let payload = wire::encode(frame).map_err(|error| error.to_string())?;
    wire::write_frame(out, &payload)
        .and_then(|()| out.flush())
        .map_err(|error| error.to_string())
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
    std::process::exit(i32::from(run::<H>(make())));
}
