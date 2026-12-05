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
use std::sync::mpsc::{self, SyncSender, TrySendError};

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
            writeln!(
                io::stderr().lock(),
                "torchsnap: the log file cannot be written: {error}"
            )
            .ok();
        }
    })
}

/// A [`LogFile`] fed through a queue by a writer thread.
pub struct FileSink {
    lines: SyncSender<String>,
}

impl FileSink {
    /// Starts the writer thread. It ends when the sink is dropped.
    pub fn start(mut file: LogFile) -> io::Result<Self> {
        let (lines, queue) = mpsc::sync_channel::<String>(QUEUE_LINES);
        std::thread::Builder::new()
            .name("torchsnap-log-file".into())
            .spawn(move || {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the writer thread exists to wait for lines"
                )]
                while let Ok(line) = queue.recv() {
                    file.append(&line);
                }
            })?;
        Ok(Self { lines })
    }

    /// Queues `line`. A full queue or a dead writer drops it.
    pub fn write(&self, line: String) {
        match self.lines.try_send(line) {
            Ok(()) | Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {}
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
    fn the_sink_writes_queued_lines_from_its_thread() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join(FILE_NAME);
        let sink = FileSink::start(file_in(dir.path(), 1000)).expect("the thread starts");

        sink.write("queued".into());
        // Dropping the sink closes the queue; the thread drains it first.
        drop(sink);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !path.exists() && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }

        assert_eq!(fs::read_to_string(&path).expect("the file"), "queued\n");
    }

    #[test]
    fn a_full_queue_drops_lines_instead_of_blocking() {
        let (lines, _queue) = mpsc::sync_channel::<String>(1);
        let sink = FileSink { lines };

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
}
