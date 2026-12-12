// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use torchsnap_gadget_manifest::test_support::gid;

use super::*;
use crate::GadgetInstaller;
use crate::paths::InstallPaths;
use crate::queue::{InstallRequestId, QueueContext, RequestStateView};
use crate::registered::RegisteredGadgets;
use crate::staging::StagingArea;
use torchsnap_gadget_services::gadget_source::test_helpers::archive_with_manifest;

struct TestQueue {
    _root: tempfile::TempDir,
    queue: Arc<InstallQueue>,
    paths: InstallPaths,
}

impl TestQueue {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("create temp dir");
        let paths = InstallPaths::new(&root.path().join("data"), &root.path().join("cache"));
        let queue = Arc::new(InstallQueue::new());
        queue.start(QueueContext {
            installer: GadgetInstaller::new(paths.clone(), RegisteredGadgets::default()),
            staging: StagingArea::new(root.path().join("staging")),
            platform: None,
            own_dirs: Vec::new(),
            provenance: Arc::new(crate::provenance::NoProvenance),
        });
        Self {
            _root: root,
            queue,
            paths,
        }
    }

    /// Staging runs on a worker thread; wait until every request
    /// has left the `Staging` state.
    fn wait_until_processed(&self) -> Vec<crate::queue::InstallRequestView> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snapshot = self.queue.snapshot();
            if snapshot
                .iter()
                .all(|r| !matches!(r.state, RequestStateView::Staging))
            {
                return snapshot;
            }
            assert!(Instant::now() < deadline, "staging did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn submit_ready(&self, archive: &Path) -> InstallRequestId {
        submit_picked(
            &self.queue,
            &[archive.display().to_string()],
            InstallOrigin::SettingsPicker,
        );
        let snapshot = self.wait_until_processed();
        assert_eq!(snapshot.len(), 1);
        assert!(matches!(snapshot[0].state, RequestStateView::Ready { .. }));
        snapshot[0].id.clone()
    }
}

#[test]
fn a_picked_archive_appears_in_the_snapshot_with_its_review() {
    let test = TestQueue::new();
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    test.submit_ready(&archive);

    let snapshot = test.queue.snapshot();
    assert_eq!(snapshot[0].origin, InstallOrigin::SettingsPicker);
    let RequestStateView::Ready { review } = &snapshot[0].state else {
        panic!("expected a ready request");
    };
    assert_eq!(review.gadget.id, "weather");
}

#[test]
fn confirming_installs_the_archive_and_returns_the_outcome() {
    let test = TestQueue::new();
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = test.submit_ready(&archive);

    let outcome = test.queue.confirm(&id).expect("confirm succeeds");

    assert_eq!(outcome.id, "weather");
    assert!(outcome.requires_restart);
    assert!(test.paths.archive(&gid("weather")).exists());
    assert!(test.queue.snapshot().is_empty());
}

#[test]
fn confirming_an_unknown_request_is_an_error() {
    let test = TestQueue::new();

    let error = test
        .queue
        .confirm(&InstallRequestId::new("01unknown"))
        .expect_err("unknown request");

    assert!(format!("{error:#}").contains("unknown install request"));
}

#[test]
fn dismissing_removes_the_request() {
    let test = TestQueue::new();
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let id = test.submit_ready(&archive);

    test.queue.dismiss(&id).expect("dismiss succeeds");

    assert!(test.queue.snapshot().is_empty());
    assert!(!test.paths.archive(&gid("weather")).exists());
}

// =========================================================
// Files opened by the OS
// =========================================================

#[test]
fn opened_archive_urls_are_queued() {
    let test = TestQueue::new();
    let queue = Arc::clone(&test.queue);
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let file_url = url::Url::from_file_path(&archive).expect("absolute path");

    let submitted = submit_inputs(
        &queue,
        [file_url.as_str()],
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert_eq!(submitted.queued.len(), 1);
    assert_eq!(submitted.buffered, 0);
    assert_eq!(queue.snapshot()[0].origin, InstallOrigin::OsOpenFile);
}

#[test]
fn opened_urls_that_are_not_archives_are_ignored() {
    let queue = Arc::new(InstallQueue::new());

    let submitted = submit_inputs(
        &queue,
        [
            "https://example.com/weather.torchsnap",
            "file:///tmp/notes.txt",
        ],
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert!(submitted.is_empty());
}

/// Before `setup` starts the queue, opened files are held back;
/// `setup` then queues them and opens the settings window itself.
#[test]
fn opened_files_before_start_are_buffered() {
    let queue = Arc::new(InstallQueue::new());

    let submitted = submit_inputs(
        &queue,
        ["file:///tmp/weather.torchsnap"],
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert!(submitted.queued.is_empty());
    assert_eq!(submitted.buffered, 1);
}

// =========================================================
// Shared intake
// =========================================================

#[test]
fn inputs_keep_the_origin_of_their_channel() {
    let test = TestQueue::new();
    let queue = Arc::clone(&test.queue);
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    submit_inputs(
        &queue,
        [archive.as_os_str()],
        Path::new("/"),
        InstallOrigin::CommandLine,
    );

    assert_eq!(queue.snapshot()[0].origin, InstallOrigin::CommandLine);
}

#[test]
fn the_first_input_is_an_input_not_a_program_name() {
    let test = TestQueue::new();
    let queue = Arc::clone(&test.queue);
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    let submitted = submit_inputs(
        &queue,
        [archive.as_os_str()],
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert_eq!(submitted.queued.len(), 1);
}

/// Flags are the command line's business; the intake itself takes a
/// file name that starts with a dash as the file it is.
#[test]
fn a_dash_prefixed_archive_name_is_queued() {
    let test = TestQueue::new();
    let queue = Arc::clone(&test.queue);
    let (src, _archive) = archive_with_manifest("weather", "1.0.0", "");
    let dashed = src.path().join("-weather.torchsnap");
    std::fs::write(&dashed, b"not read until processing").expect("write archive stand-in");

    let submitted = submit_inputs(
        &queue,
        [dashed.as_os_str()],
        Path::new("/"),
        InstallOrigin::CommandLine,
    );

    assert_eq!(submitted.queued.len(), 1);
}

#[test]
fn the_same_archive_twice_is_queued_once() {
    let test = TestQueue::new();
    let queue = Arc::clone(&test.queue);
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    let submitted = submit_inputs(
        &queue,
        [archive.as_os_str(), archive.as_os_str()],
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert_eq!(submitted.queued.len(), 1);
    assert_eq!(queue.snapshot().len(), 1);
}

#[test]
fn inputs_queue_in_order_and_skip_what_is_not_an_archive() {
    let test = TestQueue::new();
    let queue = Arc::clone(&test.queue);
    let (_src_a, first) = archive_with_manifest("weather", "1.0.0", "");
    let (_src_b, second) = archive_with_manifest("clock", "1.0.0", "");
    let first_url = url::Url::from_file_path(&first).expect("absolute path");
    let second_url = url::Url::from_file_path(&second).expect("absolute path");

    let submitted = submit_inputs(
        &queue,
        [
            first_url.as_str(),
            "file:///tmp/notes.txt",
            second_url.as_str(),
        ],
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert_eq!(submitted.queued.len(), 2);
    let snapshot = queue.snapshot();
    assert_eq!(snapshot[0].source_path, first.display().to_string());
    assert_eq!(snapshot[1].source_path, second.display().to_string());
}

#[test]
fn no_inputs_submit_nothing() {
    let queue = Arc::new(InstallQueue::new());

    let submitted = submit_inputs(
        &queue,
        Vec::<&OsStr>::new(),
        Path::new("/"),
        InstallOrigin::OsOpenFile,
    );

    assert!(submitted.is_empty());
}

// =========================================================
// Command line
// =========================================================

fn args(values: &[&str]) -> Vec<std::ffi::OsString> {
    values.iter().map(std::ffi::OsString::from).collect()
}

#[test]
fn command_line_skips_the_program_name_and_flags() {
    let test = TestQueue::new();
    let queue = Arc::clone(&test.queue);
    let (_src, archive) = archive_with_manifest("weather", "1.0.0", "");

    let submitted = submit_command_line(
        &queue,
        vec![
            std::ffi::OsString::from("/Applications/Torchsnap.app/Contents/MacOS/torchsnap"),
            std::ffi::OsString::from("--flag"),
            archive.clone().into_os_string(),
        ],
        Path::new("/"),
    );

    assert_eq!(submitted.queued.len(), 1);
    let snapshot = queue.snapshot();
    assert_eq!(snapshot[0].origin, InstallOrigin::CommandLine);
    assert_eq!(snapshot[0].source_path, archive.display().to_string());
}

#[test]
fn command_line_paths_resolve_against_the_working_directory() {
    let test = TestQueue::new();
    let queue = Arc::clone(&test.queue);
    let (src, archive) = archive_with_manifest("weather", "1.0.0", "");
    let file_name = archive.file_name().expect("archive has a file name");

    submit_command_line(
        &queue,
        vec![
            std::ffi::OsString::from("torchsnap"),
            file_name.to_os_string(),
        ],
        src.path(),
    );

    assert_eq!(
        queue.snapshot()[0].source_path,
        archive.display().to_string()
    );
}

#[test]
fn a_launch_without_files_submits_nothing() {
    let queue = Arc::new(InstallQueue::new());

    let submitted = submit_command_line(&queue, args(&["torchsnap"]), Path::new("/"));

    assert!(submitted.is_empty());
}

#[test]
fn command_line_files_before_start_are_buffered() {
    let queue = Arc::new(InstallQueue::new());

    let submitted = submit_command_line(
        &queue,
        args(&["torchsnap", "/tmp/weather.torchsnap"]),
        Path::new("/"),
    );

    assert_eq!(submitted.buffered, 1);
    assert!(!submitted.is_empty());
}

#[cfg(unix)]
#[test]
fn non_utf8_command_line_paths_are_kept() {
    use std::os::unix::ffi::OsStrExt as _;

    let queue = Arc::new(InstallQueue::new());
    let raw = OsStr::from_bytes(b"/tmp/caf\xe9.torchsnap").to_os_string();

    let submitted = submit_command_line(
        &queue,
        vec![std::ffi::OsString::from("torchsnap"), raw],
        Path::new("/"),
    );

    assert_eq!(submitted.buffered, 1);
}
