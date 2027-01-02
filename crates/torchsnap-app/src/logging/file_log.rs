// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The log file of a packaged app: `torchsnap.log` in `AppDirs::log_dir`,
//! `~/Library/Logs/Torchsnap/` on macOS and `~/.local/state/app.torchsnap/`
//! by default on Linux.
//!
//! A packaged app has no stderr, and the console collects nothing while
//! its setting is off, so without a file a failure in the field leaves no
//! trace (ADR 0040). A file holds at most [`MAX_BYTES`] plus one line.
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
use std::time::{Instant, SystemTime};

use flate2::Compression;
use flate2::write::GzEncoder;
use torchsnap_base::console::Stack;
use torchsnap_base::time::local_time;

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

/// The file-system call a [`LogFile`] makes that a test must be able to
/// break: the renames of a rotation and of a compression.
pub trait Renamer: Send {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
}

/// [`fs::rename`].
struct FsRenamer;

impl Renamer for FsRenamer {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
}

/// What the writer's compression tells the outside, so a test can wait on
/// it or hold it instead of sleeping.
pub trait CompressionWatcher: Send {
    /// A step of the compression is about to run.
    fn step_begins(&mut self) {}
    /// An archive was finished and the staging file is gone.
    fn archive_finished(&mut self) {}
}

/// Tells nobody.
struct Unwatched;

impl CompressionWatcher for Unwatched {}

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
    renamer: Box<dyn Renamer>,
    watcher: Box<dyn CompressionWatcher>,
}

impl LogFile {
    pub fn new(path: PathBuf, cap: u64, report: ErrorReport) -> Self {
        Self::with_parts(path, cap, report, Box::new(FsRenamer), Box::new(Unwatched))
    }

    /// A file whose renames go through `renamer` and whose compression
    /// reports to `watcher`.
    pub fn with_parts(
        path: PathBuf,
        cap: u64,
        report: ErrorReport,
        renamer: Box<dyn Renamer>,
        watcher: Box<dyn CompressionWatcher>,
    ) -> Self {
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
            renamer,
            watcher,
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
        self.renamer.rename(from, to)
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
        if !self.pending {
            return;
        }
        self.watcher.step_begins();
        match self.step() {
            Ok(true) => {}
            Ok(false) => {
                self.pending = false;
                self.reported[Failure::Compress as usize] = false;
                self.watcher.archive_finished();
            }
            Err(error) => {
                self.pending = false;
                self.running = None;
                self.report_once(Failure::Compress, &error);
                for leftover in [temp_path(&self.path), staging_path(&self.path)] {
                    // A leftover that cannot be removed is cleared by the
                    // next compression, which starts by removing it.
                    torchsnap_base::best_effort::discard(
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
            torchsnap_base::best_effort::discard(
                writeln!(
                    io::stderr().lock(),
                    "torchsnap: the log file cannot be written: {error}"
                ),
                "a failed write has nowhere left to be reported",
            );
        }
    })
}

/// The local time as the log file and `crash.log` write it: RFC 3339 to the
/// second, with a numeric offset also in UTC.
pub fn timestamp() -> String {
    local_time(SystemTime::now())
        .strftime("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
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
        torchsnap_base::panics::recovering(|| resolve(stack))
    }));
    let Ok(frames) = resolved else {
        file.append(line);
        return;
    };
    let text = crate::logging::log::file_stack(&frames);
    match stacks.admit(kind, now, text.len()) {
        Admit::Yes => file.append(&format!("{line} stack={text}")),
        verdict => {
            file.append(line);
            if verdict == Admit::NoAndSay {
                file.append(&format!(
                    "{} WARN torchsnap_app::logging::file_log: {} stacks were left out of the log file, more than {} KiB of stack text per {} s",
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
                torchsnap_base::best_effort::discard(done.send(()), "the receiver may be gone");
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
            "{} WARN torchsnap_app::logging::file_log: {missed} log lines were dropped, the queue was full",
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
            torchsnap_base::best_effort::discard(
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
            torchsnap_base::best_effort::discard(
                writer.join(),
                "a panic of the writer has no one left to report to",
            );
        }
    }
}

#[cfg(test)]
#[path = "file_log_tests.rs"]
mod tests;
