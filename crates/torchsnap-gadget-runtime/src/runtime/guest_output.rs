// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// A gadget's stdout and stderr
//
// A gadget's `println!` and `eprintln!` land in the console collector as
// the gadget's own records, as if it had called `logging.log`: source is
// the gadget id, origin `Guest`, the operation is the guest call that
// printed. The terminal of the host is not involved, so a bundled app
// loses nothing, and a write to a full pipe cannot hold a call past its
// ceiling (ADR 0045).
//
// stdout is a debug record per line and stderr a warn record, which the
// collector also mirrors to the log file and, in debug builds, to the
// host's stderr.
//
// The sink never waits and holds a bounded amount. Per stream and per
// guest call it takes `MAX_BYTES_PER_CALL` bytes and writes at most
// `MAX_LINES_PER_CALL` records of at most `MAX_LINE_BYTES` bytes each.
// What exceeds that is dropped and counted, and the call's end writes one
// warn record that says how much.
// =========================================================

use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use tokio::io::AsyncWrite;
use wasmtime_wasi::cli::{IsTerminal, StdoutStream};
use wasmtime_wasi_io::async_trait;
use wasmtime_wasi_io::poll::Pollable;
use wasmtime_wasi_io::streams::{OutputStream, StreamResult};

use torchsnap_base::console::{Level, Log, OpId};

/// The longest line that becomes a record. The console keeps 4 KiB of a
/// message; a quarter of that is enough for a print and keeps 256 lines
/// of one call to a quarter of a MiB.
pub(crate) const MAX_LINE_BYTES: usize = 1024;

/// How many lines of one stream become records in one guest call.
pub(crate) const MAX_LINES_PER_CALL: usize = 256;

/// How many bytes of one stream the sink looks at in one guest call. A
/// gadget that prints a line per item of a long list reaches the line cap
/// first. The byte cap bounds the scan of a gadget that prints no
/// newlines.
pub(crate) const MAX_BYTES_PER_CALL: usize = 64 * 1024;

/// What `check-write` offers: the guest writes in pieces of this size
/// at most, so a single `write` never hands the sink more.
const WRITE_PERMIT: usize = 64 * 1024;

/// The stdout and stderr sinks of one instance.
///
/// Dropping them writes what a gadget printed outside of any call or after
/// the last one, so a trailing unterminated line is not lost with the
/// instance.
pub(crate) struct GuestOutputs {
    pub(crate) stdout: GuestOutput,
    pub(crate) stderr: GuestOutput,
}

impl GuestOutputs {
    /// Sinks that write to `console`, which names the gadget.
    pub(crate) fn new(console: &Log) -> Self {
        Self {
            stdout: GuestOutput::new(console, "stdout", Level::Debug),
            stderr: GuestOutput::new(console, "stderr", Level::Warn),
        }
    }

    /// A guest call of operation `op` starts: its records belong to `op`
    /// and its caps are fresh.
    pub(crate) fn begin_call(&self, op: Option<OpId>) {
        self.stdout.begin_call(op);
        self.stderr.begin_call(op);
    }

    /// The guest call ended. Each stream writes its unterminated line and
    /// the note about what it dropped.
    pub(crate) fn end_call(&self) {
        self.stdout.end_call();
        self.stderr.end_call();
    }
}

impl Drop for GuestOutputs {
    fn drop(&mut self) {
        self.end_call();
    }
}

/// One output stream of a gadget. Clones share one state, as WASI hands
/// the guest a fresh stream handle for every `get-stdout`.
#[derive(Clone)]
pub(crate) struct GuestOutput {
    shared: Arc<Shared>,
}

struct Shared {
    console: Log,
    /// `stdout` or `stderr`, for the note.
    name: &'static str,
    level: Level,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    op: Option<OpId>,
    /// The line being read, cut at `MAX_LINE_BYTES`.
    line: Vec<u8>,
    /// Bytes of the line being read beyond `MAX_LINE_BYTES`.
    line_cut: usize,
    /// What this call has used of its caps.
    lines: usize,
    bytes: usize,
    /// What this call dropped, for the note.
    dropped_lines: usize,
    dropped_bytes: usize,
}

impl GuestOutput {
    fn new(console: &Log, name: &'static str, level: Level) -> Self {
        Self {
            shared: Arc::new(Shared {
                console: console.clone(),
                name,
                level,
                state: Mutex::new(State::default()),
            }),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn begin_call(&self, op: Option<OpId>) {
        let mut state = self.state();
        state.op = op;
        state.lines = 0;
        state.bytes = 0;
        state.dropped_lines = 0;
        state.dropped_bytes = 0;
    }

    fn end_call(&self) {
        let mut state = self.state();
        if !state.line.is_empty() || state.line_cut > 0 {
            self.finish_line(&mut state);
        }
        if state.dropped_lines > 0 || state.dropped_bytes > 0 {
            self.shared.console.collector().record_guest(
                self.gadget(),
                state.op,
                Level::Warn,
                format!(
                    "{} was cut: {} lines and {} bytes dropped in this call",
                    self.shared.name, state.dropped_lines, state.dropped_bytes
                ),
                Vec::new(),
                None,
            );
        }
        *state = State::default();
    }

    fn gadget(&self) -> &str {
        self.shared.console.gadget().unwrap_or("gadget")
    }

    /// Take what the guest wrote: complete lines become records, the rest
    /// waits in `line` for its newline or the end of the call.
    fn take(&self, written: &[u8]) {
        let mut state = self.state();
        let room = MAX_BYTES_PER_CALL.saturating_sub(state.bytes);
        let (taken, refused) = written.split_at(written.len().min(room));
        state.bytes += taken.len();
        state.dropped_bytes += refused.len();

        for piece in taken.split_inclusive(|byte| *byte == b'\n') {
            let (text, ends_line) = match piece.split_last() {
                Some((b'\n', text)) => (text, true),
                _ => (piece, false),
            };
            let kept = text.len().min(MAX_LINE_BYTES - state.line.len());
            state.line.extend_from_slice(&text[..kept]);
            state.line_cut += text.len() - kept;
            if ends_line {
                self.finish_line(&mut state);
            }
        }
    }

    /// Write the line read so far as a record, if the caps allow it, and
    /// start the next line.
    fn finish_line(&self, state: &mut State) {
        let mut line = std::mem::take(&mut state.line);
        let cut = std::mem::take(&mut state.line_cut);
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        if line.is_empty() && cut == 0 {
            return;
        }
        if state.lines >= MAX_LINES_PER_CALL {
            state.dropped_lines += 1;
            state.dropped_bytes += line.len() + cut;
            return;
        }
        state.lines += 1;
        state.dropped_bytes += cut;

        let level = self.shared.level;
        if !self.shared.console.collector().wants_guest_record(level) {
            return;
        }
        let mut message = String::from_utf8_lossy(&line).into_owned();
        if cut > 0 {
            message.push('…');
        }
        self.shared.console.collector().record_guest(
            self.gadget(),
            state.op,
            level,
            message,
            Vec::new(),
            None,
        );
    }
}

impl IsTerminal for GuestOutput {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdoutStream for GuestOutput {
    fn p2_stream(&self) -> Box<dyn OutputStream> {
        Box::new(self.clone())
    }

    fn async_stream(&self) -> Box<dyn AsyncWrite + Send + Sync> {
        Box::new(self.clone())
    }
}

#[async_trait]
impl Pollable for GuestOutput {
    async fn ready(&mut self) {}
}

impl OutputStream for GuestOutput {
    fn write(&mut self, bytes: wasmtime_wasi_io::bytes::Bytes) -> StreamResult<()> {
        self.take(&bytes);
        Ok(())
    }

    fn flush(&mut self) -> StreamResult<()> {
        Ok(())
    }

    fn check_write(&mut self) -> StreamResult<usize> {
        Ok(WRITE_PERMIT)
    }
}

impl AsyncWrite for GuestOutput {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.take(buf);
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
#[path = "guest_output_tests.rs"]
mod tests;
