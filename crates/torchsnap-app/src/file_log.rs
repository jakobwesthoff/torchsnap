// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The log file of a packaged app: `~/Library/Logs/Torchsnap/torchsnap.log`.
//!
//! A packaged app has no stderr, and the console collects nothing while
//! its setting is off, so without a file a failure in the field leaves no
//! trace (ADR 0091). The file takes `warn` and `error` records only. It
//! holds at most [`MAX_BYTES`] plus one line, and one older generation
//! `torchsnap.log.1`.
//!
//! Two parts:
//! - [`LogFile`] does the I/O on the calling thread: creates the directory
//!   and the file on the first line, rotates at the cap, reports the first
//!   I/O error and drops every line after a failure it cannot recover from.
//! - [`FileSink`] puts a [`LogFile`] behind a bounded queue and a writer
//!   thread. The logger runs on every thread, the main thread included,
//!   and a disk that stalls must not stall the UI, so a full queue drops
//!   the new line instead of waiting.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::thread::JoinHandle;
use std::time::Instant;

use torchsnap_core::console::Stack;

/// The size at which the file is rotated.
pub const MAX_BYTES: u64 = 1024 * 1024;

/// Lines waiting for the writer thread. A warn storm beyond this is
/// dropped rather than buffered without bound.
const QUEUE_LINES: usize = 256;

/// The file name inside the log directory.
pub const FILE_NAME: &str = "torchsnap.log";

/// What gets told about an I/O error. It is called once per [`LogFile`].
pub type ErrorReport = Box<dyn FnMut(&io::Error) + Send>;

/// The older generation of `path`: `torchsnap.log` becomes `torchsnap.log.1`.
fn rotated_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".1");
    PathBuf::from(name)
}

pub struct LogFile {
    path: PathBuf,
    cap: u64,
    /// `None` until the first line, and again after a rotation or an error.
    open: Option<(File, u64)>,
    report: ErrorReport,
    reported: bool,
}

impl LogFile {
    pub fn new(path: PathBuf, cap: u64, report: ErrorReport) -> Self {
        Self {
            path,
            cap,
            open: None,
            report,
            reported: false,
        }
    }

    /// Appends `line` and a newline. Never fails: the first error goes to
    /// the report, later ones are dropped silently, and the next line
    /// tries again, so a log directory that appears later still works.
    pub fn append(&mut self, line: &str) {
        if let Err(error) = self.try_append(line) {
            self.open = None;
            if !self.reported {
                self.reported = true;
                (self.report)(&error);
            }
        }
    }

    fn try_append(&mut self, line: &str) -> io::Result<()> {
        let needed = line.len() as u64 + 1;
        if self.open.is_none() {
            self.open = Some(self.open_file()?);
        }
        let current = self.open.as_ref().map_or(0, |(_, size)| *size);
        // An empty file takes a line of any length: rotating it would
        // only move the same oversized line to the older generation.
        if current > 0 && current + needed > self.cap {
            self.open = None;
            fs::rename(&self.path, rotated_path(&self.path))?;
            self.open = Some(self.open_file()?);
        }
        if let Some((file, size)) = self.open.as_mut() {
            file.write_all(format!("{line}\n").as_bytes())?;
            *size += needed;
        }
        Ok(())
    }

    /// Opens the file for appending, creating its directory first. An
    /// existing file continues where the last run stopped.
    fn open_file(&self) -> io::Result<(File, u64)> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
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

/// The stack text the file takes per window. A burst of errors that each
/// carry a stack must not replace the 2 MiB of the two files in seconds.
pub const STACK_BYTES_PER_WINDOW: usize = 64 * 1024;

/// The window of [`STACK_BYTES_PER_WINDOW`].
pub const STACK_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Admit {
    Yes,
    /// Over budget, and the first time in this window.
    NoAndSay,
    No,
}

/// Counts the stack text of a window. The time is a parameter so a test can
/// move it.
struct StackBudget {
    window_start: Instant,
    bytes: usize,
    said: bool,
}

impl StackBudget {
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

    /// Whether a stack is still worth resolving: none is once the window
    /// has turned one away, so a burst of errors resolves no more than it
    /// can write.
    fn has_room(&mut self, now: Instant) -> bool {
        self.roll(now);
        !self.said
    }

    fn admit(&mut self, now: Instant, bytes: usize) -> Admit {
        self.roll(now);
        if self.bytes + bytes <= STACK_BYTES_PER_WINDOW {
            self.bytes += bytes;
            return Admit::Yes;
        }
        if self.said {
            Admit::No
        } else {
            self.said = true;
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
    stacks: &mut StackBudget,
) {
    let now = Instant::now();
    if !stacks.has_room(now) {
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
    match stacks.admit(now, text.len()) {
        Admit::Yes => file.append(&format!("{line} stack={text}")),
        verdict => {
            file.append(line);
            if verdict == Admit::NoAndSay {
                file.append(&format!(
                    "{} WARN torchsnap_app::file_log: stacks were left out of the log file, more than {} KiB of stack text per {} s",
                    timestamp(),
                    STACK_BYTES_PER_WINDOW / 1024,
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
    Stacked(String, Stack),
    /// Answered once every line queued before it is written.
    Flush(mpsc::Sender<()>),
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
            .spawn(move || {
                let mut stacks = StackBudget::new(Instant::now());
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the writer thread exists to wait for lines"
                )]
                while let Ok(message) = messages.recv() {
                    match message {
                        Message::Line(line) => file.append(&line),
                        Message::Stacked(line, stack) => {
                            append_stacked(&mut file, &line, &stack, &resolve, &mut stacks);
                        }
                        Message::Flush(done) => {
                            // The asker may have stopped waiting.
                            torchsnap_core::best_effort::discard(
                                done.send(()),
                                "the receiver may be gone",
                            );
                        }
                    }
                }
            })?;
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
    pub fn write_with_stack(&self, line: String, stack: Stack) {
        self.queue_message(Message::Stacked(line, stack));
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

    #[test]
    fn a_second_rotation_replaces_the_older_generation() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut file = file_in(dir.path(), 8);

        for line in ["aaaaaa", "bbbbbb", "cccccc"] {
            file.append(line);
        }

        let path = dir.path().join(FILE_NAME);
        assert_eq!(
            fs::read_to_string(rotated_path(&path)).expect("the older file"),
            "bbbbbb\n"
        );
        assert_eq!(fs::read_to_string(&path).expect("the new file"), "cccccc\n");
        assert_eq!(fs::read_dir(dir.path()).expect("the dir").count(), 2);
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
                    Message::Line(line) | Message::Stacked(line, _) => {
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

        assert_eq!(budget.admit(start, STACK_BYTES_PER_WINDOW - 10), Admit::Yes);
        assert_eq!(budget.admit(start, 10), Admit::Yes);
        assert_eq!(budget.admit(start, 1), Admit::NoAndSay);
        assert_eq!(budget.admit(start, 1), Admit::No);

        let next = start + STACK_WINDOW;
        assert_eq!(budget.admit(next, 100), Admit::Yes, "a new window");
        assert_eq!(budget.admit(next, STACK_BYTES_PER_WINDOW), Admit::NoAndSay);
    }

    #[test]
    fn a_line_with_a_stack_ends_with_the_text_the_writer_resolved() {
        let _serial = crate::log::stack_serial();
        let dir = tempfile::tempdir().expect("a temp dir");
        let sink = FileSink::start(file_in(dir.path(), 1 << 20)).expect("the writer starts");

        sink.write_with_stack(
            "2026-11-17T21:00:00+01:00 ERROR t: failed".to_owned(),
            Stack::capture_unbudgeted(),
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

        // About 40 frames of 100 bytes make 4 KiB or more per stack: 64
        // stacks exceed the 64 KiB window.
        for n in 0..200 {
            sink.write_with_stack(format!("ERROR t: failed {n}"), Stack::capture_unbudgeted());
        }
        sink.flush();

        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file");
        let lines: Vec<_> = text.lines().collect();
        let with_stack = lines.iter().filter(|l| l.contains(" stack=")).count();
        let notes = lines
            .iter()
            .filter(|l| l.contains("stacks were left out"))
            .count();
        assert!(with_stack > 0 && with_stack < 200, "{with_stack}");
        assert_eq!(notes, 1);
        let failed = lines
            .iter()
            .filter(|l| l.contains("ERROR t: failed"))
            .count();
        assert_eq!(failed, 200, "no line is lost to the budget");
        let stack_bytes: usize = lines
            .iter()
            .filter_map(|l| l.rsplit_once(" stack=").map(|(_, stack)| stack.len()))
            .sum();
        assert!(stack_bytes <= STACK_BYTES_PER_WINDOW, "{stack_bytes}");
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

        // 16 stacks of 4000 bytes fit into the 64 KiB window, the 17th does
        // not, and none after it is worth a resolution.
        for n in 0..30 {
            sink.write_with_stack(format!("ERROR t: failed {n}"), Stack::capture_unbudgeted());
        }
        sink.flush();

        assert_eq!(calls.load(Ordering::SeqCst), 17);
        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file");
        assert_eq!(text.lines().filter(|l| l.contains(" stack=")).count(), 16);
        assert_eq!(text.lines().filter(|l| l.contains("failed")).count(), 30);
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

        sink.write_with_stack("ERROR t: first".to_owned(), Stack::capture_unbudgeted());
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
