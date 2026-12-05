// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The log file of a packaged app: `~/Library/Logs/Torchsnap/torchsnap.log`.
//!
//! A packaged app has no stderr, and the console collects nothing while
//! its setting is off, so without a file a failure in the field leaves no
//! trace (ADR 0091). A file holds at most [`MAX_BYTES`] plus one line.
//! [`KEPT_FILES`] files stay: `torchsnap.log`, the newest finished file
//! `torchsnap.log.1` as plain text, and `torchsnap.log.2.gz` to
//! `torchsnap.log.9.gz`, gzip-compressed.
//!
//! Two parts:
//! - [`LogFile`] does the I/O on the calling thread: creates the directory
//!   and the file on the first line, rotates at the cap, reports the first
//!   I/O error and drops every line after a failure it cannot recover from.
//!   A rotation only renames files; the compression of the file that was
//!   `.1` is left to [`LogFile::compress_pending`], which the writer runs
//!   when its queue is empty, so a line or a flush never waits for it.
//! - [`FileSink`] puts a [`LogFile`] behind a bounded queue and a writer
//!   thread. The logger runs on every thread, the main thread included,
//!   and a disk that stalls must not stall the UI, so a full queue drops
//!   the new line instead of waiting.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TryRecvError, TrySendError};
use std::thread::JoinHandle;
use std::time::Instant;

use flate2::Compression;
use flate2::write::GzEncoder;
use torchsnap_core::console::Stack;

/// The size at which the file is rotated.
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// How many files stay on disk: the current one, `.1` and `.2.gz` to
/// `.9.gz`. Between a rotation and the compression that follows it, the
/// staging file of [`LogFile::compress_pending`] is one more.
pub const KEPT_FILES: usize = 10;

/// Lines waiting for the writer thread. A warn storm beyond this is
/// dropped rather than buffered without bound.
const QUEUE_LINES: usize = 256;

/// The file name inside the log directory.
pub const FILE_NAME: &str = "torchsnap.log";

/// What gets told about an I/O error. It is called once per [`LogFile`].
pub type ErrorReport = Box<dyn FnMut(&io::Error) + Send>;

/// `torchsnap.log` becomes `torchsnap.log.1`, the newest finished file.
fn rotated_path(path: &Path) -> PathBuf {
    suffixed(path, ".1")
}

/// The compressed generation `n` (2 and up): `torchsnap.log.2.gz`.
fn compressed_path(path: &Path, generation: usize) -> PathBuf {
    suffixed(path, &format!(".{generation}.gz"))
}

/// Where the file that was `.1` waits for its compression.
fn staging_path(path: &Path) -> PathBuf {
    suffixed(path, ".compress")
}

/// Where the compression writes before it renames to `.2.gz`, so no
/// reader ever sees a half-written archive under its final name.
fn temp_path(path: &Path) -> PathBuf {
    suffixed(path, ".2.gz.tmp")
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// What a failure of the file is about. Each kind is told once until it
/// clears, so a lasting failure of one kind does not hide another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    Write,
    Rotate,
    Compress,
}

/// A compression that has started: the file it reads and the archive it
/// writes.
struct Running {
    source: File,
    encoder: GzEncoder<File>,
}

/// The archive a rotation moves first: the one below the oldest that stays.
const FIRST_SHIFT: usize = KEPT_FILES - 2;

/// How much of the staging file one compression step takes. The writer
/// looks at its queue between two steps, so a line that arrives waits for
/// one chunk and not for the whole file.
const CHUNK_BYTES: usize = 64 * 1024;

/// Opens a file without following a symbolic link at its last component, so
/// a link planted where the log files go cannot send a write elsewhere.
fn without_links(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options
}

/// Removes what is at `path`, a file, a link or a folder, if anything is.
fn clear_path(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub struct LogFile {
    path: PathBuf,
    cap: u64,
    /// `None` until the first line, and again after a rotation or an error.
    open: Option<(File, u64)>,
    report: ErrorReport,
    reported: [bool; 3],
    /// A staging file waits for its compression.
    pending: bool,
    /// The compression of the staging file, once it has started.
    running: Option<Running>,
    /// The steps of a rotation that is under way. A step that failed leaves
    /// the rest of them for the next attempt, and the steps that are done
    /// are not done again: shifting the archives once per line would push
    /// them all out within a few lines.
    /// The highest archive that still has to move up. The shift goes from
    /// the top down, so the ones above it have moved already.
    shift_left: usize,
    staged: bool,
    /// Told after each successful compression, so a test waits for the
    /// writer's idle turn instead of sleeping.
    #[cfg(test)]
    compressed: Option<mpsc::Sender<()>>,
    /// Runs at the start of each compression step, so a test can hold the
    /// writer inside a compression.
    #[cfg(test)]
    step_hook: Option<Box<dyn FnMut() + Send>>,
    /// A rename to this path fails, so a test can break one step of a
    /// rotation.
    #[cfg(test)]
    fail_rename_to: Option<PathBuf>,
}

impl LogFile {
    pub fn new(path: PathBuf, cap: u64, report: ErrorReport) -> Self {
        Self {
            path,
            cap,
            open: None,
            report,
            reported: [false; 3],
            pending: false,
            running: None,
            shift_left: FIRST_SHIFT,
            staged: false,
            #[cfg(test)]
            compressed: None,
            #[cfg(test)]
            step_hook: None,
            #[cfg(test)]
            fail_rename_to: None,
        }
    }

    /// A rename that does not mind the source being gone: the generations
    /// beyond the ones that exist so far are missing by design.
    fn rename_if_present(&self, from: &Path, to: &Path) -> io::Result<()> {
        match self.rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        #[cfg(test)]
        if self.fail_rename_to.as_deref() == Some(to) {
            return Err(io::Error::other("a rename that a test broke"));
        }
        fs::rename(from, to)
    }

    /// Appends `line` and a newline. Never fails: the first error of a kind
    /// goes to the report, later ones are dropped silently until the kind
    /// works again, and the next line tries again, so a log directory that
    /// appears later still works.
    pub fn append(&mut self, line: &str) {
        match self.try_append(line) {
            Ok(()) => self.reported[Failure::Write as usize] = false,
            Err((kind, error)) => {
                self.open = None;
                self.report_once(kind, &error);
            }
        }
    }

    fn report_once(&mut self, kind: Failure, error: &io::Error) {
        if !self.reported[kind as usize] {
            self.reported[kind as usize] = true;
            (self.report)(error);
        }
    }

    fn try_append(&mut self, line: &str) -> Result<(), (Failure, io::Error)> {
        let needed = line.len() as u64 + 1;
        if self.open.is_none() {
            self.open = Some(self.open_file().map_err(|error| (Failure::Write, error))?);
        }
        let current = self.open.as_ref().map_or(0, |(_, size)| *size);
        // An empty file takes a line of any length: rotating it would
        // only move the same oversized line to the older generation.
        if current > 0 && current + needed > self.cap {
            self.open = None;
            self.rotate().map_err(|error| (Failure::Rotate, error))?;
            self.reported[Failure::Rotate as usize] = false;
            self.open = Some(self.open_file().map_err(|error| (Failure::Write, error))?);
        }
        if let Some((file, size)) = self.open.as_mut() {
            file.write_all(format!("{line}\n").as_bytes())
                .map_err(|error| (Failure::Write, error))?;
            *size += needed;
        }
        Ok(())
    }

    /// Makes room for a new file by renames alone: every compressed
    /// generation moves one up and the oldest goes, the file that was `.1`
    /// moves to the staging name and the current file becomes `.1`.
    /// Compressing here would hold the line that caused the rotation, and
    /// everything behind it, for as long as a few megabytes take to deflate.
    fn rotate(&mut self) -> io::Result<()> {
        // A staging file the writer never got to must be compressed before
        // it can be replaced.
        self.compress_pending();
        while self.shift_left >= 2 {
            let generation = self.shift_left;
            // The renames overwrite: what moves into `.{KEPT_FILES - 1}.gz`
            // replaces the oldest generation, which is how a tenth file goes.
            self.rename_if_present(
                &compressed_path(&self.path, generation),
                &compressed_path(&self.path, generation + 1),
            )?;
            self.shift_left = generation - 1;
        }
        if !self.staged {
            match self.rename(&rotated_path(&self.path), &staging_path(&self.path)) {
                Ok(()) => self.pending = true,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            self.staged = true;
        }
        self.rename(&self.path, &rotated_path(&self.path))?;
        self.shift_left = FIRST_SHIFT;
        self.staged = false;
        Ok(())
    }

    /// Compresses what is left of the staging file, all of it.
    pub fn compress_pending(&mut self) {
        while self.pending {
            self.compress_step();
        }
    }

    /// Compresses one chunk of the staging file, and finishes the archive
    /// with the last one. A failure is reported once and costs only that
    /// file: it and the half-written archive are removed, so the next
    /// rotation finds the names free.
    pub fn compress_step(&mut self) {
        #[cfg(test)]
        if let Some(hook) = self.step_hook.as_mut() {
            hook();
        }
        if !self.pending {
            return;
        }
        match self.step() {
            Ok(true) => {}
            Ok(false) => {
                self.pending = false;
                self.reported[Failure::Compress as usize] = false;
                #[cfg(test)]
                if let Some(told) = &self.compressed {
                    torchsnap_core::best_effort::discard(
                        told.send(()),
                        "the test may have stopped waiting",
                    );
                }
            }
            Err(error) => {
                self.pending = false;
                self.running = None;
                self.report_once(Failure::Compress, &error);
                for leftover in [temp_path(&self.path), staging_path(&self.path)] {
                    // A leftover that cannot be removed is cleared by the
                    // next compression, which starts by removing it.
                    torchsnap_core::best_effort::discard(
                        clear_path(&leftover),
                        "the next compression clears a leftover again",
                    );
                }
            }
        }
    }

    /// One step of the compression. `true` says there is more to do.
    fn step(&mut self) -> io::Result<bool> {
        if self.running.is_none() {
            let staging = staging_path(&self.path);
            // Only a regular file is compressed: a link planted at the
            // staging name would send the archive somewhere it should not.
            if !fs::symlink_metadata(&staging)?.file_type().is_file() {
                clear_path(&staging)?;
                return Ok(false);
            }
            let source = without_links(OpenOptions::new().read(true)).open(&staging)?;
            // The temp name is cleared first and then created new, which
            // refuses to follow a link or reuse a file that is in the way.
            let temp = temp_path(&self.path);
            clear_path(&temp)?;
            let archive =
                without_links(OpenOptions::new().write(true).create_new(true)).open(&temp)?;
            self.running = Some(Running {
                source,
                encoder: GzEncoder::new(archive, Compression::default()),
            });
        }
        let Some(running) = self.running.as_mut() else {
            return Ok(false);
        };
        let mut chunk = vec![0_u8; CHUNK_BYTES];
        let read = io::Read::read(&mut running.source, &mut chunk)?;
        if read > 0 {
            running.encoder.write_all(&chunk[..read])?;
            return Ok(true);
        }
        if let Some(done) = self.running.take() {
            done.encoder.finish()?;
        }
        self.rename(&temp_path(&self.path), &compressed_path(&self.path, 2))?;
        fs::remove_file(staging_path(&self.path))?;
        Ok(false)
    }

    /// Whether the staging file waits for its compression.
    pub fn has_pending(&self) -> bool {
        self.pending
    }

    /// Opens the file for appending, creating its directory first. An
    /// existing file continues where the last run stopped, and a staging
    /// file the last run left behind is compressed later. A link at the
    /// file's name is refused.
    fn open_file(&mut self) -> io::Result<(File, u64)> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        if staging_path(&self.path).exists() {
            self.pending = true;
        }
        // Opening a pipe for writing waits for a reader, which would hold the
        // writer thread for good. Only a regular file is a log file.
        match fs::symlink_metadata(&self.path) {
            Ok(meta) if !meta.file_type().is_file() => {
                return Err(io::Error::other(
                    "the log file's path is not a regular file",
                ));
            }
            _ => {}
        }
        let file = without_links(OpenOptions::new().create(true).append(true)).open(&self.path)?;
        let size = file.metadata()?.len();
        Ok((file, size))
    }
}

/// The report of this build: debug builds tell stderr, a release build
/// has no stderr to tell.
pub fn stderr_report() -> ErrorReport {
    Box::new(|error| {
        if cfg!(debug_assertions) {
            // The logger cannot log its own failure, and a failed write
            // to stderr has nowhere left to be reported.
            torchsnap_core::best_effort::discard(
                writeln!(
                    io::stderr().lock(),
                    "torchsnap: the log file cannot be written: {error}"
                ),
                "a failed write has nowhere left to be reported",
            );
        }
    })
}

/// The time of a line, RFC 3339 to the second.
pub fn timestamp() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// The stack text of errors the file takes per window.
pub const STACK_BYTES_ERRORS: usize = 960 * 1024;

/// The stack text of warnings the file takes per window, apart from the
/// errors' share so a burst of warnings cannot use up the budget errors
/// need.
pub const STACK_BYTES_WARNS: usize = 320 * 1024;

/// Which share of the stack budget a line's stack counts against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackKind {
    Error,
    Warn,
}

/// The window of [`STACK_BYTES_ERRORS`].
pub const STACK_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Admit {
    Yes,
    /// Over budget, and the first time in this window.
    NoAndSay,
    No,
}

/// Counts the stack text of a window, apart for errors and warnings. The
/// time is a parameter so a test can move it.
struct StackBudget {
    errors: Share,
    warns: Share,
}

/// One kind's count in the current window.
struct Share {
    window_start: Instant,
    bytes: usize,
    said: bool,
}

impl Share {
    fn new(now: Instant) -> Self {
        Self {
            window_start: now,
            bytes: 0,
            said: false,
        }
    }

    /// Starts a new window when the old one is over.
    fn roll(&mut self, now: Instant) {
        if now.duration_since(self.window_start) >= STACK_WINDOW {
            *self = Self::new(now);
        }
    }
}

impl StackBudget {
    fn new(now: Instant) -> Self {
        Self {
            errors: Share::new(now),
            warns: Share::new(now),
        }
    }

    fn share(&mut self, kind: StackKind) -> (&mut Share, usize) {
        match kind {
            StackKind::Error => (&mut self.errors, STACK_BYTES_ERRORS),
            StackKind::Warn => (&mut self.warns, STACK_BYTES_WARNS),
        }
    }

    /// Whether a stack is still worth resolving: none is once the window
    /// has turned one of this kind away, so a burst resolves no more than
    /// it can write. The other kind's share is not touched.
    fn has_room(&mut self, kind: StackKind, now: Instant) -> bool {
        let (share, _) = self.share(kind);
        share.roll(now);
        !share.said
    }

    fn admit(&mut self, kind: StackKind, now: Instant, bytes: usize) -> Admit {
        let (share, limit) = self.share(kind);
        share.roll(now);
        if share.bytes + bytes <= limit {
            share.bytes += bytes;
            return Admit::Yes;
        }
        if share.said {
            Admit::No
        } else {
            share.said = true;
            Admit::NoAndSay
        }
    }
}

/// Writes `line` with the text of `stack` at its end, as far as the stack
/// budget and the resolution allow. The line is written in every case.
fn append_stacked(
    file: &mut LogFile,
    line: &str,
    stack: &Stack,
    resolve: &Resolver,
    kind: StackKind,
    stacks: &mut StackBudget,
) {
    let now = Instant::now();
    if !stacks.has_room(kind, now) {
        file.append(line);
        return;
    }
    // A resolution that panics costs the line its stack and nothing else:
    // the writer must outlive it, and the scope tells the panic hook that
    // this panic is caught.
    let resolved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        torchsnap_core::panics::recovering(|| resolve(stack))
    }));
    let Ok(frames) = resolved else {
        file.append(line);
        return;
    };
    let text = crate::log::file_stack(&frames);
    match stacks.admit(kind, now, text.len()) {
        Admit::Yes => file.append(&format!("{line} stack={text}")),
        verdict => {
            file.append(line);
            if verdict == Admit::NoAndSay {
                file.append(&format!(
                    "{} WARN torchsnap_app::file_log: {} stacks were left out of the log file, more than {} KiB of stack text per {} s",
                    timestamp(),
                    match kind {
                        StackKind::Error => "error",
                        StackKind::Warn => "warning",
                    },
                    match kind {
                        StackKind::Error => STACK_BYTES_ERRORS,
                        StackKind::Warn => STACK_BYTES_WARNS,
                    } / 1024,
                    STACK_WINDOW.as_secs()
                ));
            }
        }
    }
}

/// Turns a stack into the text of its frames, on the writer thread.
pub type Resolver = Box<dyn Fn(&Stack) -> String + Send>;

/// What the writer thread takes from its queue.
enum Message {
    Line(String),
    /// A line that ends with the stack it was written from. The writer
    /// resolves the stack, off the threads that log.
    Stacked(String, Stack, StackKind),
    /// Answered once every line queued before it is written.
    Flush(mpsc::Sender<()>),
}

/// The writer thread's body: writes what the queue holds, and compresses a
/// finished file only while nothing waits.
fn writer_loop(messages: &mpsc::Receiver<Message>, file: &mut LogFile, resolve: &Resolver) {
    let mut stacks = StackBudget::new(Instant::now());
    loop {
        let message = match messages.try_recv() {
            Ok(message) => message,
            // Nothing waits: the time to compress a finished file.
            Err(TryRecvError::Empty) if file.has_pending() => {
                file.compress_step();
                continue;
            }
            Err(TryRecvError::Empty) =>
            {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the writer thread exists to wait for lines"
                )]
                match messages.recv() {
                    Ok(message) => message,
                    Err(_closed) => break,
                }
            }
            Err(TryRecvError::Disconnected) => break,
        };
        match message {
            Message::Line(line) => file.append(&line),
            Message::Stacked(line, stack, kind) => {
                append_stacked(file, &line, &stack, resolve, kind, &mut stacks);
            }
            Message::Flush(done) => {
                // The asker may have stopped waiting.
                torchsnap_core::best_effort::discard(done.send(()), "the receiver may be gone");
            }
        }
    }
    // The queue is closed: finish the compression a quit would otherwise
    // leave to the next start.
    file.compress_pending();
}

/// A [`LogFile`] fed through a queue by a writer thread.
pub struct FileSink {
    /// `None` only while dropping, to close the queue before the join.
    queue: Option<SyncSender<Message>>,
    writer: Option<JoinHandle<()>>,
    /// Lines a full queue refused since the last note.
    dropped: AtomicU64,
}

impl FileSink {
    /// Starts the writer thread. Dropping the sink closes the queue, lets
    /// the thread write what is queued and joins it.
    pub fn start(file: LogFile) -> io::Result<Self> {
        Self::start_resolving(file, Box::new(Stack::text))
    }

    /// [`start`](Self::start) with the function that turns a stack into
    /// text. Tests pass one that counts its calls or fails.
    pub fn start_resolving(mut file: LogFile, resolve: Resolver) -> io::Result<Self> {
        let (queue, messages) = mpsc::sync_channel::<Message>(QUEUE_LINES);
        let writer = std::thread::Builder::new()
            .name("torchsnap-log-file".into())
            .spawn(move || writer_loop(&messages, &mut file, &resolve))?;
        Ok(Self {
            queue: Some(queue),
            writer: Some(writer),
            dropped: AtomicU64::new(0),
        })
    }

    /// Like [`flush`](Self::flush) for a panic hook: it neither blocks on a
    /// full queue nor waits longer than `limit` for a stalled disk. Says
    /// whether the lines were written.
    pub fn flush_bounded(&self, limit: std::time::Duration) -> bool {
        let Some(queue) = &self.queue else {
            return false;
        };
        self.queue_drop_note(queue);
        let (done, written) = mpsc::channel();
        if queue.try_send(Message::Flush(done)).is_err() {
            return false;
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "a bounded flush waits for the writer, for at most `limit`"
        )]
        written.recv_timeout(limit).is_ok()
    }

    /// Queues `line`. A full queue or a dead writer drops it; the lines a
    /// full queue refused are reported by one note ahead of the next line
    /// that finds room.
    pub fn write(&self, line: String) {
        self.queue_message(Message::Line(line));
    }

    /// Queues `line` to end with `stack` once the writer has turned it into
    /// text. Dropped like any line when the queue is full.
    pub fn write_with_stack(&self, line: String, stack: Stack, kind: StackKind) {
        self.queue_message(Message::Stacked(line, stack, kind));
    }

    fn queue_message(&self, message: Message) {
        let Some(queue) = &self.queue else { return };
        self.queue_drop_note(queue);
        if let Err(TrySendError::Full(_)) = queue.try_send(message) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Queues the note about refused lines, if there are any and the
    /// queue has room for it; otherwise they stay counted.
    fn queue_drop_note(&self, queue: &SyncSender<Message>) {
        let missed = self.dropped.swap(0, Ordering::Relaxed);
        if missed == 0 {
            return;
        }
        let note = format!(
            "{} WARN torchsnap_app::file_log: {missed} log lines were dropped, the queue was full",
            timestamp()
        );
        if queue.try_send(Message::Line(note)).is_err() {
            self.dropped.fetch_add(missed, Ordering::Relaxed);
        }
    }

    /// Returns when every line queued so far is written. It waits for the
    /// disk, so it belongs at quit and in tests, not on the UI thread.
    pub fn flush(&self) {
        let Some(queue) = &self.queue else { return };
        let (done, written) = mpsc::channel();
        self.queue_drop_note(queue);
        // A blocking send: a flush that was dropped under a full queue
        // would return before the lines it covers are written.
        if queue.send(Message::Flush(done)).is_ok() {
            #[expect(
                clippy::disallowed_methods,
                reason = "flush exists to wait for the writer"
            )]
            torchsnap_core::best_effort::discard(
                written.recv(),
                "a writer that ended has nothing left to flush",
            );
        }
    }
}

impl Drop for FileSink {
    fn drop(&mut self) {
        self.queue = None;
        if let Some(writer) = self.writer.take() {
            // A panic of the writer has no one left to report to.
            torchsnap_core::best_effort::discard(
                writer.join(),
                "a panic of the writer has no one left to report to",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    fn quiet() -> ErrorReport {
        Box::new(|_| {})
    }

    fn file_in(dir: &Path, cap: u64) -> LogFile {
        LogFile::new(dir.join(FILE_NAME), cap, quiet())
    }

    #[test]
    fn nothing_is_created_before_the_first_line() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let logs = dir.path().join("Logs");

        let _file = file_in(&logs, 100);

        assert!(!logs.exists());
    }

    #[test]
    fn the_first_line_creates_the_directory_and_the_file() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let logs = dir.path().join("Logs/Torchsnap");
        let mut file = file_in(&logs, 100);

        file.append("first");

        assert_eq!(
            fs::read_to_string(logs.join(FILE_NAME)).expect("the file exists"),
            "first\n"
        );
    }

    #[test]
    fn lines_append_in_order_and_continue_an_existing_file() {
        let dir = tempfile::tempdir().expect("a temp dir");
        file_in(dir.path(), 1000).append("from the last run");
        let mut file = file_in(dir.path(), 1000);

        file.append("one");
        file.append("two");

        assert_eq!(
            fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file exists"),
            "from the last run\none\ntwo\n"
        );
    }

    #[test]
    fn a_line_that_would_pass_the_cap_rotates_the_file_first() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = file_in(dir.path(), 12);

        file.append("aaaaa");
        file.append("bbbbb");
        file.append("ccccc");

        let path = dir.path().join(FILE_NAME);
        assert_eq!(
            fs::read_to_string(rotated_path(&path)).expect("the older file"),
            "aaaaa\nbbbbb\n"
        );
        assert_eq!(fs::read_to_string(&path).expect("the new file"), "ccccc\n");
    }

    /// The text inside `torchsnap.log.<generation>.gz`.
    fn gunzipped(path: &Path, generation: usize) -> String {
        use std::io::Read as _;
        let file = File::open(compressed_path(path, generation)).expect("the archive exists");
        let mut text = String::new();
        flate2::read::GzDecoder::new(file)
            .read_to_string(&mut text)
            .expect("a valid gzip stream");
        text
    }

    /// The names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("the dir")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// A file of a cap that takes exactly one 6-byte line plus its newline.
    fn one_line_files(dir: &Path) -> LogFile {
        file_in(dir, 8)
    }

    #[test]
    fn the_newest_finished_file_stays_plain_text_as_dot_one() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = one_line_files(dir.path());

        file.append("aaaaaa");
        file.append("bbbbbb");

        let path = dir.path().join(FILE_NAME);
        assert_eq!(
            fs::read_to_string(rotated_path(&path)).expect("the plain file"),
            "aaaaaa\n"
        );
        assert_eq!(names(dir.path()), ["torchsnap.log", "torchsnap.log.1"]);
    }

    #[test]
    fn a_rotation_renames_only_and_the_compression_waits_for_its_turn() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = one_line_files(dir.path());
        for line in ["aaaaaa", "bbbbbb", "cccccc"] {
            file.append(line);
        }
        let path = dir.path().join(FILE_NAME);

        assert_eq!(
            fs::read_to_string(&path).expect("the line that rotated"),
            "cccccc\n",
            "the line that caused the rotation is written"
        );
        assert!(file.has_pending());
        assert!(
            !compressed_path(&path, 2).exists(),
            "nothing is compressed yet"
        );
        assert!(staging_path(&path).exists());

        file.compress_pending();

        assert_eq!(gunzipped(&path, 2), "aaaaaa\n");
        assert_eq!(
            fs::read_to_string(rotated_path(&path)).expect("the plain file"),
            "bbbbbb\n"
        );
        assert!(!staging_path(&path).exists());
        assert!(!file.has_pending());
    }

    #[test]
    fn a_second_rotation_with_a_file_still_waiting_compresses_it_first() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = one_line_files(dir.path());

        for line in ["aaaaaa", "bbbbbb", "cccccc", "dddddd"] {
            file.append(line);
        }
        file.compress_pending();

        let path = dir.path().join(FILE_NAME);
        assert_eq!(gunzipped(&path, 3), "aaaaaa\n");
        assert_eq!(gunzipped(&path, 2), "bbbbbb\n");
        assert_eq!(
            fs::read_to_string(rotated_path(&path)).expect("the plain file"),
            "cccccc\n"
        );
    }

    #[test]
    fn only_ten_files_stay_and_the_oldest_generation_goes() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = one_line_files(dir.path());

        for n in 0..14 {
            file.append(&format!("line{n:02}"));
            file.compress_pending();
        }

        let mut expected = vec!["torchsnap.log".to_owned(), "torchsnap.log.1".to_owned()];
        expected.extend((2..KEPT_FILES).map(|n| format!("torchsnap.log.{n}.gz")));
        expected.sort();
        assert_eq!(names(dir.path()), expected);
        let path = dir.path().join(FILE_NAME);
        // 14 lines: line13 is current, line12 is .1, line11 the first
        // archive and line04 the last one that is kept.
        assert_eq!(gunzipped(&path, 2), "line11\n");
        assert_eq!(gunzipped(&path, KEPT_FILES - 1), "line04\n");
    }

    #[test]
    fn a_compression_that_fails_still_rotates_and_reports_once() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let reports = Arc::new(Mutex::new(0_usize));
        let seen = reports.clone();
        let mut file = LogFile::new(
            dir.path().join(FILE_NAME),
            8,
            Box::new(move |_| *seen.lock().expect("never poisoned") += 1),
        );
        let path = dir.path().join(FILE_NAME);
        // The archive cannot be put in place, so the compression fails.
        file.fail_rename_to = Some(compressed_path(&path, 2));
        for line in ["aaaaaa", "bbbbbb", "cccccc"] {
            file.append(line);
        }

        file.compress_pending();

        assert_eq!(*reports.lock().expect("never poisoned"), 1);
        assert_eq!(fs::read_to_string(&path).expect("current"), "cccccc\n");
        assert_eq!(
            fs::read_to_string(rotated_path(&path)).expect("the newest finished file"),
            "bbbbbb\n"
        );
        assert!(!staging_path(&path).exists(), "the failed file is dropped");
        assert!(!temp_path(&path).exists());
        assert!(!compressed_path(&path, 2).exists());
    }

    #[test]
    fn a_staging_file_left_by_the_last_run_is_compressed_after_a_restart() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        fs::write(staging_path(&path), "from the crash\n").expect("a leftover");
        let mut file = one_line_files(dir.path());
        assert!(!file.has_pending(), "nothing is read before the first line");

        file.append("first");
        assert!(file.has_pending());
        file.compress_pending();

        assert_eq!(gunzipped(&path, 2), "from the crash\n");
        assert!(!staging_path(&path).exists());
    }

    #[test]
    fn a_leftover_temp_file_does_not_stop_the_next_compression() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = one_line_files(dir.path());
        let path = dir.path().join(FILE_NAME);
        fs::write(temp_path(&path), "half an archive").expect("a leftover");

        for line in ["aaaaaa", "bbbbbb", "cccccc"] {
            file.append(line);
        }
        file.compress_pending();

        assert_eq!(gunzipped(&path, 2), "aaaaaa\n");
        assert!(!temp_path(&path).exists());
    }

    // ---- the compression yields to waiting lines ------------------

    /// Holds every compression step of `file` until the test sends a
    /// permit. Returns the permits and a signal for each step that began.
    fn gated(file: &mut LogFile) -> (mpsc::Sender<()>, mpsc::Receiver<()>) {
        let (permit, permitted) = mpsc::channel::<()>();
        let (began_tx, began) = mpsc::channel::<()>();
        file.step_hook = Some(Box::new(move || {
            torchsnap_core::best_effort::discard(began_tx.send(()), "the test may be gone");
            #[expect(
                clippy::disallowed_methods,
                reason = "the test holds the step until it permits it"
            )]
            torchsnap_core::best_effort::discard(
                permitted.recv(),
                "a dropped permit ends the wait",
            );
        }));
        (permit, began)
    }

    /// Three lines of 100 KB with a cap of 150 KB: the third rotation leaves
    /// the first line in the staging file, two chunks of 64 KiB.
    fn big_lines() -> [String; 3] {
        ["a", "b", "c"].map(|letter| letter.repeat(100_000))
    }

    #[test]
    fn a_line_that_waits_is_written_between_the_chunks_of_a_compression() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let mut file = file_in(dir.path(), 150_000);
        let (permit, began) = gated(&mut file);
        let sink = FileSink::start(file).expect("the writer starts");
        // Declared after the sink, so a failing assertion drops the permits
        // first and lets the writer end instead of hanging the join.
        let permit = permit;
        for line in big_lines() {
            sink.write(line);
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "the test waits for the writer's step, bounded"
        )]
        let first = began.recv_timeout(std::time::Duration::from_secs(10));
        assert!(first.is_ok(), "the compression starts when nothing waits");

        sink.write("waiting".to_owned());
        permit.send(()).expect("the writer holds its step");

        #[expect(
            clippy::disallowed_methods,
            reason = "the test waits for the writer's step, bounded"
        )]
        let second = began.recv_timeout(std::time::Duration::from_secs(10));
        assert!(
            second.is_ok(),
            "the writer comes back between two chunks of one compression"
        );
        let text = std::fs::read_to_string(&path).expect("the file");
        assert!(
            text.ends_with("waiting\n"),
            "the waiting line is written first"
        );
        assert!(
            !compressed_path(&path, 2).exists(),
            "the compression is not finished"
        );
        drop(permit);
        drop(sink);
        assert!(compressed_path(&path, 2).exists());
    }

    #[test]
    fn a_flush_is_answered_before_a_compression_starts_when_lines_wait() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = file_in(dir.path(), 150_000);
        let (permit, _began) = gated(&mut file);
        let (queue, messages) = mpsc::sync_channel::<Message>(QUEUE_LINES);
        let (done, answered) = mpsc::channel();
        for line in big_lines() {
            queue.send(Message::Line(line)).expect("room");
        }
        queue.send(Message::Flush(done)).expect("room");
        let writer = std::thread::spawn(move || {
            let resolve: Resolver = Box::new(|_| String::new());
            writer_loop(&messages, &mut file, &resolve);
        });

        #[expect(
            clippy::disallowed_methods,
            reason = "the test waits for the answer, bounded"
        )]
        let flushed = answered.recv_timeout(std::time::Duration::from_secs(10));

        assert!(
            flushed.is_ok(),
            "the flush waited behind a compression that a waiting message could have gone before"
        );
        drop(permit);
        drop(queue);
        writer.join().expect("the writer ends");
    }

    // ---- a rotation that fails ------------------------------------

    fn plant(dir: &Path, generation: usize, text: &str) {
        std::fs::write(compressed_path(&dir.join(FILE_NAME), generation), text)
            .expect("an archive");
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn a_rotation_that_fails_moves_the_archives_once_and_is_resumed() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        plant(dir.path(), 2, "two");
        plant(dir.path(), 3, "three");
        let mut file = file_in(dir.path(), 12);
        file.append("aaaaa");
        file.append("bbbbb");
        file.fail_rename_to = Some(rotated_path(&path));

        for _ in 0..3 {
            file.append("ccccc");
        }

        assert_eq!(read(&compressed_path(&path, 3)), "two", "moved once");
        assert_eq!(read(&compressed_path(&path, 4)), "three", "moved once");
        assert!(!compressed_path(&path, 5).exists(), "not moved again");
        file.fail_rename_to = None;
        file.append("ccccc");
        assert_eq!(read(&rotated_path(&path)), "aaaaa\nbbbbb\n");
        assert_eq!(read(&path), "ccccc\n");
        assert_eq!(read(&compressed_path(&path, 3)), "two");
        assert_eq!(read(&compressed_path(&path, 4)), "three");
    }

    #[test]
    fn a_shift_that_fails_partway_does_not_move_the_archives_again_on_the_retry() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        for generation in 2..=8 {
            plant(dir.path(), generation, &format!("old{generation}"));
        }
        let mut file = file_in(dir.path(), 12);
        file.append("aaaaa");
        file.append("bbbbb");
        // 8 to 9, 7 to 8 and 6 to 7 work, and 5 to 6 fails.
        file.fail_rename_to = Some(compressed_path(&path, 6));

        for _ in 0..3 {
            file.append("ccccc");
        }

        assert_eq!(read(&compressed_path(&path, 9)), "old8", "moved once");
        assert_eq!(read(&compressed_path(&path, 8)), "old7", "moved once");
        assert_eq!(read(&compressed_path(&path, 7)), "old6", "moved once");
        assert_eq!(
            read(&compressed_path(&path, 5)),
            "old5",
            "waits for its turn"
        );
        file.fail_rename_to = None;
        file.append("ccccc");
        assert_eq!(read(&compressed_path(&path, 6)), "old5");
        assert_eq!(read(&compressed_path(&path, 9)), "old8");
        assert_eq!(read(&rotated_path(&path)), "aaaaa\nbbbbb\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_log_path_that_is_not_a_regular_file_is_skipped_and_reported_once() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let made = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).expect("a path");
        // SAFETY: `made` is a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(made.as_ptr(), 0o600) }, 0, "a FIFO");
        let reports = Arc::new(Mutex::new(0_usize));
        let seen = reports.clone();
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let mut file = LogFile::new(
                path,
                1000,
                Box::new(move |_| *seen.lock().expect("never poisoned") += 1),
            );
            file.append("one");
            file.append("two");
            torchsnap_core::best_effort::discard(done.send(()), "the test may be gone");
        });

        #[expect(
            clippy::disallowed_methods,
            reason = "the test waits for a writer that must not block, bounded"
        )]
        let returned = finished.recv_timeout(std::time::Duration::from_secs(5));

        assert!(returned.is_ok(), "opening a FIFO for writing blocks");
        assert_eq!(*reports.lock().expect("never poisoned"), 1);
    }

    #[test]
    fn each_kind_of_failure_is_reported_once_until_it_clears() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let reports = Arc::new(Mutex::new(0_usize));
        let seen = reports.clone();
        let mut file = LogFile::new(
            path.clone(),
            12,
            Box::new(move |_| *seen.lock().expect("never poisoned") += 1),
        );
        let count = || *reports.lock().expect("never poisoned");
        file.append("aaaaa");
        file.append("bbbbb");

        file.fail_rename_to = Some(rotated_path(&path));
        file.append("ccccc");
        file.append("ccccc");
        assert_eq!(count(), 1, "a rotation that keeps failing is told once");

        // A write failure is another kind and is told as well.
        let blocker = dir.path().join("logs");
        std::fs::write(&blocker, "x").expect("a blocker");
        let mut blocked = LogFile::new(
            blocker.join(FILE_NAME),
            12,
            Box::new({
                let seen = reports.clone();
                move |_| *seen.lock().expect("never poisoned") += 1
            }),
        );
        blocked.append("one");
        assert_eq!(count(), 2);

        // The rotation succeeds, and its next failure is told again.
        file.fail_rename_to = None;
        file.append("ccccc");
        file.fail_rename_to = Some(rotated_path(&path));
        file.append("ddddd");
        file.append("ddddd");
        file.append("ddddd");
        assert_eq!(count(), 3, "a failure after a success is told again");
    }

    // ---- what a planted name can do -------------------------------

    #[test]
    fn a_temp_name_that_is_a_directory_is_cleared_and_the_compression_works() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        std::fs::create_dir_all(temp_path(&path)).expect("a blocker");
        std::fs::write(temp_path(&path).join("inside"), "x").expect("a file inside");
        let mut file = one_line_files(dir.path());
        for line in ["aaaaaa", "bbbbbb", "cccccc"] {
            file.append(line);
        }

        file.compress_pending();

        assert_eq!(gunzipped(&path, 2), "aaaaaa\n");
        assert!(!temp_path(&path).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_at_the_temp_name_does_not_truncate_what_it_points_to() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let victim = dir.path().join("victim");
        std::fs::write(&victim, "keep me").expect("a victim");
        std::os::unix::fs::symlink(&victim, temp_path(&path)).expect("a symlink");
        let mut file = one_line_files(dir.path());
        for line in ["aaaaaa", "bbbbbb", "cccccc"] {
            file.append(line);
        }

        file.compress_pending();

        assert_eq!(read(&victim), "keep me");
        assert_eq!(gunzipped(&path, 2), "aaaaaa\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_as_the_newest_finished_file_is_not_compressed_into_an_archive() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let victim = dir.path().join("victim");
        std::fs::write(&victim, "secret text").expect("a victim");
        std::os::unix::fs::symlink(&victim, rotated_path(&path)).expect("a symlink");
        let mut file = one_line_files(dir.path());
        for line in ["aaaaaa", "bbbbbb"] {
            file.append(line);
        }

        file.compress_pending();

        assert_eq!(read(&victim), "secret text");
        let archive = compressed_path(&path, 2);
        assert!(
            !archive.exists() || !gunzipped(&path, 2).contains("secret"),
            "the target of the link ended up in an archive"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_log_file_is_not_written_through() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let victim = dir.path().join("victim");
        std::fs::write(&victim, "keep me\n").expect("a victim");
        std::os::unix::fs::symlink(&victim, &path).expect("a symlink");
        let mut file = file_in(dir.path(), 1000);

        file.append("planted");

        assert_eq!(read(&victim), "keep me\n");
    }

    #[test]
    fn the_cap_is_five_mebibytes_and_ten_files_stay() {
        assert_eq!(MAX_BYTES, 5 * 1024 * 1024);
        assert_eq!(KEPT_FILES, 10);
        // The gadget limit of core is sized against what a host line
        // survives: nine more rotations.
        assert_eq!(
            torchsnap_core::console::FILE_RETAINED_BYTES as u64,
            (KEPT_FILES as u64 - 1) * MAX_BYTES
        );
    }

    #[test]
    fn the_writer_compresses_when_its_queue_runs_dry_without_the_sink_ending() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let (told, compressed) = mpsc::channel();
        let mut file = one_line_files(dir.path());
        file.compressed = Some(told);
        let sink = FileSink::start(file).expect("the writer starts");

        for line in ["aaaaaa", "bbbbbb", "cccccc"] {
            sink.write(line.to_owned());
        }

        #[expect(
            clippy::disallowed_methods,
            reason = "the test waits for the writer's idle turn, bounded"
        )]
        compressed
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("the idle writer compresses while the sink is alive");
        assert_eq!(gunzipped(&path, 2), "aaaaaa\n");
        drop(sink);
    }

    #[test]
    fn a_finished_sink_leaves_no_staging_file_behind() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let sink = FileSink::start(one_line_files(dir.path())).expect("the writer starts");

        for line in ["aaaaaa", "bbbbbb", "cccccc"] {
            sink.write(line.to_owned());
        }
        drop(sink);

        assert_eq!(gunzipped(&path, 2), "aaaaaa\n");
        assert!(!staging_path(&path).exists());
    }

    #[test]
    fn rotation_counts_the_size_of_a_file_left_by_the_last_run() {
        let dir = tempfile::tempdir().expect("a temp dir");
        file_in(dir.path(), 12).append("aaaaa");
        let mut file = file_in(dir.path(), 12);

        file.append("bbbbb");
        file.append("ccccc");

        let path = dir.path().join(FILE_NAME);
        assert_eq!(
            fs::read_to_string(rotated_path(&path)).expect("the older file"),
            "aaaaa\nbbbbb\n"
        );
    }

    #[test]
    fn a_line_longer_than_the_cap_is_written_whole_into_an_empty_file() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = file_in(dir.path(), 4);

        file.append("a line far beyond the cap");

        let path = dir.path().join(FILE_NAME);
        assert_eq!(
            fs::read_to_string(&path).expect("the file"),
            "a line far beyond the cap\n"
        );
        assert!(!rotated_path(&path).exists());
    }

    #[test]
    fn an_io_error_is_swallowed_and_reported_once() {
        let dir = tempfile::tempdir().expect("a temp dir");
        // A regular file where the directory should be: creating the
        // directory fails every time.
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "x").expect("a blocker file");
        let reports = Arc::new(Mutex::new(Vec::new()));
        let seen = reports.clone();
        let mut file = LogFile::new(
            blocker.join(FILE_NAME),
            100,
            Box::new(move |error| {
                seen.lock()
                    .expect("a test report is never poisoned")
                    .push(error.to_string());
            }),
        );

        file.append("one");
        file.append("two");
        file.append("three");

        assert_eq!(
            reports.lock().expect("never poisoned").len(),
            1,
            "the error is reported once"
        );
    }

    #[test]
    fn a_log_directory_that_appears_later_is_used_after_an_error() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let blocker = dir.path().join("logs");
        fs::write(&blocker, "x").expect("a blocker file");
        let mut file = file_in(&blocker, 100);
        file.append("lost");

        fs::remove_file(&blocker).expect("remove the blocker");
        file.append("kept");

        assert_eq!(
            fs::read_to_string(blocker.join(FILE_NAME)).expect("the file"),
            "kept\n"
        );
    }

    #[test]
    fn dropping_the_sink_writes_what_is_queued() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let sink = FileSink::start(file_in(dir.path(), 1000)).expect("the thread starts");

        sink.write("queued".into());
        sink.write("also queued".into());
        drop(sink);

        assert_eq!(
            fs::read_to_string(&path).expect("the file"),
            "queued\nalso queued\n"
        );
    }

    #[test]
    fn flushing_returns_after_the_queued_lines_are_written() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let sink = FileSink::start(file_in(dir.path(), 1000)).expect("the thread starts");

        sink.write("first".into());
        sink.flush();

        assert_eq!(fs::read_to_string(&path).expect("the file"), "first\n");
    }

    #[test]
    fn a_full_queue_drops_lines_instead_of_blocking() {
        let (queue, _messages) = mpsc::sync_channel::<Message>(1);
        let sink = FileSink {
            queue: Some(queue),
            writer: None,
            dropped: AtomicU64::new(0),
        };

        for n in 0..10 {
            sink.write(format!("line {n}"));
        }
    }

    #[test]
    fn the_rotated_path_appends_one_to_the_name() {
        assert_eq!(
            rotated_path(Path::new("/l/torchsnap.log")),
            Path::new("/l/torchsnap.log.1")
        );
    }

    // ---- a queue that is full, a flush that is bounded ------------

    /// A sink whose writer thread keeps its lines in memory and starts only
    /// when `gate` is released, so a test fills the queue without a disk.
    fn gated_sink() -> (FileSink, mpsc::Sender<()>, Arc<Mutex<Vec<String>>>) {
        let (queue, messages) = mpsc::sync_channel::<Message>(QUEUE_LINES);
        let (gate, gated) = mpsc::channel::<()>();
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let kept = Arc::clone(&lines);
        let writer = std::thread::spawn(move || {
            #[expect(
                clippy::disallowed_methods,
                reason = "the test writer waits for its gate"
            )]
            gated
                .recv()
                .expect("the test releases the gate before it ends");
            #[expect(clippy::disallowed_methods, reason = "the test writer waits for lines")]
            while let Ok(message) = messages.recv() {
                match message {
                    Message::Line(line) | Message::Stacked(line, ..) => {
                        kept.lock().expect("never poisoned").push(line);
                    }
                    Message::Flush(done) => {
                        torchsnap_core::best_effort::discard(
                            done.send(()),
                            "the asker may be gone",
                        );
                    }
                }
            }
        });
        let sink = FileSink {
            queue: Some(queue),
            writer: Some(writer),
            dropped: AtomicU64::new(0),
        };
        (sink, gate, lines)
    }

    #[test]
    fn lines_dropped_by_a_full_queue_are_counted_in_a_note() {
        let (sink, gate, lines) = gated_sink();
        for n in 0..QUEUE_LINES + 40 {
            sink.write(format!("line {n}"));
        }
        gate.send(()).expect("the writer waits");
        sink.flush();
        sink.write("after".to_owned());
        sink.flush();

        let lines = lines.lock().expect("never poisoned").clone();
        assert!(lines.len() <= QUEUE_LINES + 2, "{}", lines.len());
        let note = lines
            .iter()
            .find(|line| line.contains("log lines were dropped"))
            .expect("a note names the loss");
        assert!(
            note.contains("40 log lines were dropped, the queue was full"),
            "{note}"
        );
        assert!(note.contains(" WARN "), "{note}");
        let note_at = lines.iter().position(|l| l == note).expect("listed");
        let after_at = lines.iter().position(|l| l == "after").expect("listed");
        assert!(
            note_at < after_at,
            "the note comes before the line that found room"
        );
    }

    #[test]
    fn a_bounded_flush_gives_up_on_a_stalled_writer_and_succeeds_on_a_healthy_one() {
        let (sink, gate, _lines) = gated_sink();
        sink.write("one".to_owned());

        let stalled = sink.flush_bounded(std::time::Duration::from_millis(50));

        assert!(!stalled, "the writer has not started");
        gate.send(()).expect("the writer waits");
        assert!(sink.flush_bounded(std::time::Duration::from_secs(5)));
    }

    #[test]
    fn a_bounded_flush_does_not_block_on_a_full_queue() {
        let (sink, gate, _lines) = gated_sink();
        for n in 0..QUEUE_LINES + 5 {
            sink.write(format!("line {n}"));
        }

        assert!(!sink.flush_bounded(std::time::Duration::from_millis(50)));
        drop(gate);
    }

    // ---- lines with a stack --------------------------------------

    #[test]
    fn a_stack_budget_admits_up_to_its_bytes_per_window_and_says_so_once() {
        let start = Instant::now();
        let mut budget = StackBudget::new(start);

        assert_eq!(
            budget.admit(StackKind::Error, start, STACK_BYTES_ERRORS - 10),
            Admit::Yes
        );
        assert_eq!(budget.admit(StackKind::Error, start, 10), Admit::Yes);
        assert_eq!(budget.admit(StackKind::Error, start, 1), Admit::NoAndSay);
        assert_eq!(budget.admit(StackKind::Error, start, 1), Admit::No);

        let next = start + STACK_WINDOW;
        assert_eq!(
            budget.admit(StackKind::Error, next, 100),
            Admit::Yes,
            "a new window"
        );
        assert_eq!(
            budget.admit(StackKind::Error, next, STACK_BYTES_ERRORS),
            Admit::NoAndSay
        );
    }

    #[test]
    fn an_exhausted_warn_share_leaves_the_error_stacks_intact() {
        let start = Instant::now();
        let mut budget = StackBudget::new(start);

        assert_eq!(
            budget.admit(StackKind::Warn, start, STACK_BYTES_WARNS),
            Admit::Yes
        );
        assert_eq!(budget.admit(StackKind::Warn, start, 1), Admit::NoAndSay);

        assert!(!budget.has_room(StackKind::Warn, start));
        assert!(budget.has_room(StackKind::Error, start));
        assert_eq!(budget.admit(StackKind::Error, start, 100), Admit::Yes);
    }

    #[test]
    fn a_burst_of_warn_stacks_costs_the_errors_nothing_and_says_so_once() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (resolver, _calls) = counting(4000);
        let sink =
            FileSink::start_resolving(file_in(dir.path(), 4 << 20), resolver).expect("starts");

        for n in 0..(STACK_BYTES_WARNS / 4000) + 20 {
            sink.write_with_stack(
                format!("WARN t: slow {n}"),
                Stack::capture_unbudgeted(),
                StackKind::Warn,
            );
        }
        sink.write_with_stack(
            "ERROR t: failed".to_owned(),
            Stack::capture_unbudgeted(),
            StackKind::Error,
        );
        sink.flush();

        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file");
        let error = text
            .lines()
            .find(|line| line.contains("ERROR t: failed"))
            .expect("the error line");
        assert!(error.contains(" stack="), "{error}");
        let notes: Vec<_> = text
            .lines()
            .filter(|line| line.contains("stacks were left out"))
            .collect();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("warning stacks"), "{}", notes[0]);
    }

    #[test]
    fn a_line_with_a_stack_ends_with_the_text_the_writer_resolved() {
        let _serial = crate::log::stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let sink = FileSink::start(file_in(dir.path(), 1 << 20)).expect("the writer starts");

        sink.write_with_stack(
            "2026-11-17T21:00:00+01:00 ERROR t: failed".to_owned(),
            Stack::capture_unbudgeted(),
            StackKind::Error,
        );
        sink.flush();

        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file");
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(
            text.starts_with("2026-11-17T21:00:00+01:00 ERROR t: failed stack="),
            "{text}"
        );
        assert!(
            text.contains("a_line_with_a_stack_ends_with_the_text_the_writer_resolved"),
            "{text}"
        );
    }

    #[test]
    fn stacks_over_the_budget_leave_the_line_and_one_note() {
        let _serial = crate::log::stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let sink = FileSink::start(file_in(dir.path(), 4 << 20)).expect("the writer starts");

        // About 40 frames of 100 bytes make 4 KiB or more per stack: 300
        // stacks exceed the 960 KiB window. The batches stay under the
        // queue, which would drop lines.
        for batch in 0..3 {
            for n in 0..100 {
                sink.write_with_stack(
                    format!("ERROR t: failed {}", batch * 100 + n),
                    Stack::capture_unbudgeted(),
                    StackKind::Error,
                );
            }
            sink.flush();
        }

        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file");
        let lines: Vec<_> = text.lines().collect();
        let with_stack = lines.iter().filter(|l| l.contains(" stack=")).count();
        let notes = lines
            .iter()
            .filter(|l| l.contains("stacks were left out"))
            .count();
        assert!(with_stack > 0 && with_stack < 300, "{with_stack}");
        assert_eq!(notes, 1);
        let failed = lines
            .iter()
            .filter(|l| l.contains("ERROR t: failed"))
            .count();
        assert_eq!(failed, 300, "no line is lost to the budget");
        let stack_bytes: usize = lines
            .iter()
            .filter_map(|l| l.rsplit_once(" stack=").map(|(_, stack)| stack.len()))
            .sum();
        assert!(stack_bytes <= STACK_BYTES_ERRORS, "{stack_bytes}");
    }

    // ---- the writer resolves with care ----------------------------

    /// A resolver that counts its calls and answers one frame of `bytes`.
    fn counting(bytes: usize) -> (Resolver, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let resolver: Resolver = Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            format!("   0: {}\n", "x".repeat(bytes))
        });
        (resolver, calls)
    }

    #[test]
    fn the_writer_stops_resolving_once_the_budget_has_turned_a_stack_away() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (resolver, calls) = counting(4000);
        let sink =
            FileSink::start_resolving(file_in(dir.path(), 4 << 20), resolver).expect("starts");

        // The stacks of 4000 bytes that fit into the window are written, the
        // next one is turned away, and none after it is worth a resolution.
        let fits = STACK_BYTES_ERRORS / 4000;
        let written = fits + 20;
        for batch in 0..written.div_ceil(100) {
            for n in batch * 100..((batch + 1) * 100).min(written) {
                sink.write_with_stack(
                    format!("ERROR t: failed {n}"),
                    Stack::capture_unbudgeted(),
                    StackKind::Error,
                );
            }
            sink.flush();
        }

        assert_eq!(calls.load(Ordering::SeqCst), fits + 1);
        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file");
        assert_eq!(text.lines().filter(|l| l.contains(" stack=")).count(), fits);
        assert_eq!(
            text.lines().filter(|l| l.contains("failed")).count(),
            written
        );
    }

    #[test]
    fn a_resolution_that_panics_leaves_the_plain_line_and_the_writer_alive() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let seen_in_scope = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observed = Arc::clone(&seen_in_scope);
        let resolver: Resolver = Box::new(move |_| {
            observed.store(torchsnap_core::panics::is_recovering(), Ordering::SeqCst);
            panic!("the resolution fails");
        });
        let sink =
            FileSink::start_resolving(file_in(dir.path(), 1 << 20), resolver).expect("starts");

        sink.write_with_stack(
            "ERROR t: first".to_owned(),
            Stack::capture_unbudgeted(),
            StackKind::Error,
        );
        sink.write("ERROR t: second".to_owned());
        sink.flush();

        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file");
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            ["ERROR t: first", "ERROR t: second"]
        );
        assert!(
            seen_in_scope.load(Ordering::SeqCst),
            "the panic is recovered, not a crash"
        );
    }
}
