// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{Arc, Mutex};

use super::*;

fn quiet() -> ErrorReport {
    Box::new(|_| {})
}

fn file_in(dir: &Path, cap: u64) -> LogFile {
    LogFile::new(dir.join(FILE_NAME), cap, quiet())
}

/// Renames of which a test breaks the ones that end at one path, and mends
/// them again. Clones share the one setting.
#[derive(Clone, Default)]
struct BrokenRenames(Arc<Mutex<Option<PathBuf>>>);

impl BrokenRenames {
    /// Every rename to `target` fails from now on.
    fn to(&self, target: PathBuf) {
        *self.0.lock().expect("never poisoned") = Some(target);
    }

    fn mend(&self) {
        *self.0.lock().expect("never poisoned") = None;
    }
}

impl Renamer for BrokenRenames {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        if self.0.lock().expect("never poisoned").as_deref() == Some(to) {
            return Err(io::Error::other("a rename that a test broke"));
        }
        fs::rename(from, to)
    }
}

/// A file whose renames the returned handle can break, reporting to
/// `report`.
fn breakable_file(path: PathBuf, cap: u64, report: ErrorReport) -> (LogFile, BrokenRenames) {
    let broken = BrokenRenames::default();
    let file = LogFile::with_parts(
        path,
        cap,
        report,
        Box::new(broken.clone()),
        Box::new(Unwatched),
    );
    (file, broken)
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
    let path = dir.path().join(FILE_NAME);
    let (mut file, broken) = breakable_file(
        path.clone(),
        8,
        Box::new(move |_| *seen.lock().expect("never poisoned") += 1),
    );
    // The archive cannot be put in place, so the compression fails.
    broken.to(compressed_path(&path, 2));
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

/// Holds every compression step of a file until the test sends a permit.
struct Gate {
    permitted: mpsc::Receiver<()>,
    began: mpsc::Sender<()>,
}

impl CompressionWatcher for Gate {
    fn step_begins(&mut self) {
        torchsnap_base::best_effort::discard(self.began.send(()), "the test may be gone");
        #[expect(
            clippy::disallowed_methods,
            reason = "the test holds the step until it permits it"
        )]
        torchsnap_base::best_effort::discard(
            self.permitted.recv(),
            "a dropped permit ends the wait",
        );
    }
}

/// A file of `cap` bytes whose compression steps wait for the permits the
/// test sends. Returns the permits and a signal for each step that began.
fn gated(dir: &Path, cap: u64) -> (LogFile, mpsc::Sender<()>, mpsc::Receiver<()>) {
    let (permit, permitted) = mpsc::channel::<()>();
    let (began_tx, began) = mpsc::channel::<()>();
    let file = LogFile::with_parts(
        dir.join(FILE_NAME),
        cap,
        quiet(),
        Box::new(FsRenamer),
        Box::new(Gate {
            permitted,
            began: began_tx,
        }),
    );
    (file, permit, began)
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
    let (file, permit, began) = gated(dir.path(), 150_000);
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
    let (mut file, permit, _began) = gated(dir.path(), 150_000);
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
    std::fs::write(compressed_path(&dir.join(FILE_NAME), generation), text).expect("an archive");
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
    let (mut file, broken) = breakable_file(path.clone(), 12, quiet());
    file.append("aaaaa");
    file.append("bbbbb");
    broken.to(rotated_path(&path));

    for _ in 0..3 {
        file.append("ccccc");
    }

    assert_eq!(read(&compressed_path(&path, 3)), "two", "moved once");
    assert_eq!(read(&compressed_path(&path, 4)), "three", "moved once");
    assert!(!compressed_path(&path, 5).exists(), "not moved again");
    broken.mend();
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
    let (mut file, broken) = breakable_file(path.clone(), 12, quiet());
    file.append("aaaaa");
    file.append("bbbbb");
    // 8 to 9, 7 to 8 and 6 to 7 work, and 5 to 6 fails.
    broken.to(compressed_path(&path, 6));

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
    broken.mend();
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
        torchsnap_base::best_effort::discard(done.send(()), "the test may be gone");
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
    let (mut file, broken) = breakable_file(
        path.clone(),
        12,
        Box::new(move |_| *seen.lock().expect("never poisoned") += 1),
    );
    let count = || *reports.lock().expect("never poisoned");
    file.append("aaaaa");
    file.append("bbbbb");

    broken.to(rotated_path(&path));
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
    broken.mend();
    file.append("ccccc");
    broken.to(rotated_path(&path));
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
        torchsnap_base::console::FILE_RETAINED_BYTES as u64,
        (KEPT_FILES as u64 - 1) * MAX_BYTES
    );
}

/// Tells the test each time an archive is finished.
struct Told(mpsc::Sender<()>);

impl CompressionWatcher for Told {
    fn archive_finished(&mut self) {
        torchsnap_base::best_effort::discard(self.0.send(()), "the test may have stopped waiting");
    }
}

#[test]
fn the_writer_compresses_when_its_queue_runs_dry_without_the_sink_ending() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join(FILE_NAME);
    let (told, compressed) = mpsc::channel();
    let file = LogFile::with_parts(
        path.clone(),
        8,
        quiet(),
        Box::new(FsRenamer),
        Box::new(Told(told)),
    );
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
                    torchsnap_base::best_effort::discard(done.send(()), "the asker may be gone");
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
    let sink = FileSink::start_resolving(file_in(dir.path(), 4 << 20), resolver).expect("starts");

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
    let _serial = crate::test_support::log_capture::stack_serial();
    let dir = tempfile::tempdir().expect("a temp dir");
    let sink = FileSink::start(file_in(dir.path(), 1 << 20)).expect("the writer starts");
    // Which frames survive the trimming depends on how the compiler laid
    // out the test (on macOS with Rust 1.100 the test's body has no frame
    // of its own), so the line is checked against the same stack trimmed
    // here rather than against a frame name.
    let stack = Stack::capture_unbudgeted();

    sink.write_with_stack(
        "2026-11-17T21:00:00+01:00 ERROR t: failed".to_owned(),
        stack.clone(),
        StackKind::Error,
    );
    sink.flush();

    let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).expect("the file");
    let trimmed = crate::logging::log::file_stack(&stack.text());
    assert!(
        !trimmed.is_empty(),
        "the trimming leaves frames of the harness"
    );
    assert_eq!(
        text,
        format!("2026-11-17T21:00:00+01:00 ERROR t: failed stack={trimmed}\n")
    );
}

#[test]
fn stacks_over_the_budget_leave_the_line_and_one_note() {
    let _serial = crate::test_support::log_capture::stack_serial();
    let dir = tempfile::tempdir().expect("a temp dir");
    // A resolver of a fixed size: the text of a real stack depends on the
    // build's debug info, and a build without it writes too little for 300
    // stacks to reach the window.
    let (resolver, _calls) = counting(4000);
    let sink = FileSink::start_resolving(file_in(dir.path(), 4 << 20), resolver)
        .expect("the writer starts");

    // 4000 bytes per stack: 300 stacks exceed the 960 KiB window. The
    // batches stay under the queue, which would drop lines.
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
    let sink = FileSink::start_resolving(file_in(dir.path(), 4 << 20), resolver).expect("starts");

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
        observed.store(torchsnap_base::panics::is_recovering(), Ordering::SeqCst);
        panic!("the resolution fails");
    });
    let sink = FileSink::start_resolving(file_in(dir.path(), 1 << 20), resolver).expect("starts");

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
