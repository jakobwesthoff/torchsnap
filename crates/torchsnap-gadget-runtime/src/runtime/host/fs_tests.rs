// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bindings::torchsnap::host::filesystem::{FsError as Wit, Host};

use super::super::super::requests::{RequestAccess, RequestOwner, RequestTable};
use super::super::test_support::{OP, edit_caps, failures, state_with_console};
use super::*;
use torchsnap_base::console::Collector;
use torchsnap_base::paths::ParseTimeResolver;
use torchsnap_gadget_services::caps::FilesystemCap;

fn state_with_an_empty_allowlist(collector: &Collector) -> GadgetState {
    let mut state = state_with_console(collector);
    edit_caps(&mut state, |caps| {
        caps.filesystem = Some(std::sync::Arc::new(
            FilesystemCap::new(&[], &ParseTimeResolver).expect("no patterns compile"),
        ));
    });
    state
}

#[test]
fn a_gadget_without_the_capability_is_denied_as_before_and_it_is_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    let error = state.read("/x".into()).expect_err("no capability");

    assert!(
        matches!(&error, Wit::Denied(path) if path == "/x"),
        "{error:?}"
    );
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "read_file failed: the gadget has no filesystem permission"
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn a_metadata_call_without_the_capability_is_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    state.metadata("/x".into()).expect_err("no capability");

    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(
        records[0].message,
        "metadata failed: the gadget has no filesystem permission"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_that_is_not_absolute_is_refused_as_before_and_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_an_empty_allowlist(&collector);

    let error = state.read("relative.txt".into()).expect_err("not absolute");

    assert!(
        matches!(&error, Wit::InvalidPath(why) if why == "must be absolute"),
        "{error:?}"
    );
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(
        records[0].message,
        "read_file failed: invalid path: must be absolute"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_file_is_not_found_as_before_and_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_an_empty_allowlist(&collector);

    let error = state
        .read("/no-such-dir-for-torchsnap-tests/file".into())
        .expect_err("nothing there");

    assert!(matches!(error, Wit::NotFound), "{error:?}");
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(records[0].message, "read_file failed: not found");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_metadata_call_for_a_missing_file_is_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_an_empty_allowlist(&collector);

    let error = state
        .metadata("/no-such-dir-for-torchsnap-tests/file".into())
        .expect_err("nothing there");

    assert!(matches!(error, Wit::NotFound), "{error:?}");
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(records[0].message, "metadata failed: not found");
}

use super::super::super::limits::GuestExport;

#[test]
fn only_a_view_call_refuses_dataless_files() {
    assert!(!refuses_dataless(None));
    for export in [
        GuestExport::UiDescribe,
        GuestExport::UiOpen,
        GuestExport::UiUpdate,
        GuestExport::UiClose,
    ] {
        assert!(refuses_dataless(Some(export)), "{export:?}");
    }
    for export in [
        GuestExport::Enable,
        GuestExport::Disable,
        GuestExport::Search,
        GuestExport::QueryDescribe,
        GuestExport::GadgetEventsUpdate,
        GuestExport::GadgetEventsStats,
    ] {
        assert!(!refuses_dataless(Some(export)), "{export:?}");
    }
}

#[test]
fn a_dataless_file_is_not_downloaded() {
    // The gadget's `update` that `to_gadget` reaches runs in the same
    // view call, so only a task of the gadget may wait for the file:
    // the case says it, and the SDK's text gives the advice.
    assert!(matches!(
        Wit::from(FilesystemCapError::Dataless),
        Wit::NotDownloaded
    ));
}

#[test]
fn an_oversized_read_is_too_large() {
    assert!(matches!(
        Wit::from(FilesystemCapError::TooLarge { limit: 4_096 }),
        Wit::TooLarge(4_096)
    ));
}

#[test]
fn a_directory_is_not_a_file() {
    assert!(matches!(
        Wit::from(FilesystemCapError::NotAFile),
        Wit::NotAFile
    ));
}

#[test]
fn an_io_failure_stays_io_with_its_text() {
    let error = std::io::Error::new(std::io::ErrorKind::BrokenPipe, "pipe");
    assert!(matches!(
        Wit::from(FilesystemCapError::Io(error)),
        Wit::Io(text) if text == "pipe"
    ));
}

#[test]
fn a_metadata_size_is_in_bytes() {
    let metadata = bindings::torchsnap::host::filesystem::FileMetadata::from(FileMetadata {
        size: 12,
        modified_unix_ms: 3,
        is_symlink: false,
    });
    assert_eq!(metadata.size_bytes, 12);
    assert_eq!(metadata.modified_unix_ms, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_file_reads_in_gadget_events_update_and_in_a_view_call() {
    let collector = Collector::new(true);
    let tmp = tempfile::tempdir().expect("tempdir");
    let file = tmp
        .path()
        .canonicalize()
        .expect("canonical")
        .join("notes.txt");
    std::fs::write(&file, b"milk").expect("write");
    let mut state = state_with_console(&collector);
    let pattern = file.to_str().expect("utf-8 path").to_owned();
    edit_caps(&mut state, |caps| {
        caps.filesystem = Some(std::sync::Arc::new(
            FilesystemCap::new(&[pattern], &ParseTimeResolver).expect("compiles"),
        ));
    });

    for export in [GuestExport::GadgetEventsUpdate, GuestExport::UiUpdate] {
        state.current_export = Some(export);
        let read = state.read(file.to_str().expect("utf-8 path").into());
        assert_eq!(read.expect("reads"), b"milk", "{export:?}");
    }
}

#[test]
fn a_filesystem_error_reaches_the_guest_in_its_own_case() {
    use torchsnap_gadget_services::caps::FilesystemCapError;

    assert!(matches!(
        Wit::from(FilesystemCapError::Denied("denied".into())),
        Wit::Denied(message) if message == "denied"
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::InvalidPath("bad".into())),
        Wit::InvalidPath(message) if message == "bad"
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::NotFound),
        Wit::NotFound
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::Io(std::io::Error::from_raw_os_error(13))),
        Wit::Io(message) if message == "Permission denied (os error 13)"
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::NotAFile),
        Wit::NotAFile
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::TooLarge { limit: 7 }),
        Wit::TooLarge(7)
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::Dataless),
        Wit::NotDownloaded
    ));
}

// ─── Readers ──────────────────────────────────────────────

use bindings::torchsnap::host::filesystem::HostFileReader;

/// A state whose gadget may read the one file `words.txt` below a new
/// directory, which holds `10` digits.
fn state_with_a_file(collector: &Collector) -> (GadgetState, tempfile::TempDir, String) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let file = tmp
        .path()
        .canonicalize()
        .expect("canonical")
        .join("words.txt");
    std::fs::write(&file, b"0123456789").expect("write");
    let path = file.to_str().expect("utf-8 path").to_owned();
    let mut state = state_with_console(collector);
    let pattern = path.clone();
    edit_caps(&mut state, |caps| {
        caps.filesystem = Some(std::sync::Arc::new(
            FilesystemCap::new(&[pattern], &ParseTimeResolver).expect("compiles"),
        ));
    });
    (state, tmp, path)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_answers_its_size_its_time_and_a_range() {
    let collector = Collector::new(true);
    let (mut state, _tmp, path) = state_with_a_file(&collector);

    let reader = state
        .open_read(path)
        .expect("no trap")
        .expect("the file opens");

    assert_eq!(state.size_bytes(Resource::new_borrow(reader.rep())), 10);
    assert!(state.modified_unix_ms(Resource::new_borrow(reader.rep())) > 0);
    let bytes = state.read_at(Resource::new_borrow(reader.rep()), 3, 4);
    assert_eq!(bytes.expect("reads"), b"3456");
    let bytes = state.read_at(Resource::new_borrow(reader.rep()), 10, 4);
    assert_eq!(bytes.expect("reads"), b"", "the end is empty");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_asked_for_more_than_the_cap_gets_too_large() {
    let collector = Collector::new(true);
    let (mut state, _tmp, path) = state_with_a_file(&collector);
    let reader = state.open_read(path).expect("no trap").expect("opens");

    let error = state
        .read_at(Resource::new_borrow(reader.rep()), 0, u32::MAX)
        .expect_err("too many bytes");

    assert!(
        matches!(error, Wit::TooLarge(limit) if limit == torchsnap_gadget_ui::limits::MAX_FILE_READ_BYTES),
        "{error:?}"
    );
    assert_eq!(failures(&collector, "gadget.cap.filesystem").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gadget_without_the_capability_cannot_open_a_reader() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    let error = state
        .open_read("/x".into())
        .expect("no trap")
        .expect_err("no capability");

    assert!(
        matches!(&error, Wit::Denied(path) if path == "/x"),
        "{error:?}"
    );
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(
        records[0].message,
        "open_read failed: the gadget has no filesystem permission"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_outside_the_allowlist_cannot_be_opened() {
    let collector = Collector::new(true);
    let (mut state, tmp, _path) = state_with_a_file(&collector);
    let other = tmp
        .path()
        .canonicalize()
        .expect("canonical")
        .join("other.txt");
    std::fs::write(&other, b"x").expect("write");

    let error = state
        .open_read(other.to_str().expect("utf-8 path").into())
        .expect("no trap")
        .expect_err("not on the list");

    assert!(matches!(error, Wit::Denied(_)), "{error:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ninth_open_reader_is_refused_and_a_dropped_one_frees_a_place() {
    let collector = Collector::new(true);
    let (mut state, _tmp, path) = state_with_a_file(&collector);
    let mut readers = Vec::new();
    for _ in 0..8 {
        readers.push(
            state
                .open_read(path.clone())
                .expect("no trap")
                .expect("a place is free"),
        );
    }

    let ninth = state.open_read(path.clone()).expect("no trap");

    assert!(
        matches!(&ninth, Err(Wit::Other(text)) if text.contains("8 files are open")),
        "{:?}",
        ninth.as_ref().err()
    );
    state
        .drop(readers.pop().expect("one is open"))
        .expect("drops");
    state
        .open_read(path)
        .expect("no trap")
        .expect("the dropped reader's place is free");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_the_instance_closes_every_reader() {
    let collector = Collector::new(true);
    let (mut state, _tmp, path) = state_with_a_file(&collector);
    let reader = state.open_read(path).expect("no trap").expect("opens");
    assert_eq!(state.file_reader_reps, [reader.rep()]);

    state.drain_file_readers();

    assert!(state.file_reader_reps.is_empty());
    assert!(
        state
            .wasi_table
            .get::<FileReaderEntry>(&Resource::new_borrow(reader.rep()))
            .is_err()
    );
}

#[test]
fn too_many_open_readers_read_as_an_other_failure_with_the_limit() {
    let wit = Wit::from(FilesystemCapError::TooManyOpen { limit: 8 });

    assert!(
        matches!(&wit, Wit::Other(text) if text.contains("8 files")),
        "{wit:?}"
    );
}

// =========================================================
// Picking a file
// =========================================================

mod pick {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    use super::*;
    use bindings::torchsnap::host::filesystem::PickError;
    use bindings::torchsnap::host::requests::StartError;
    use torchsnap_gadget_services::host_api::host::testing::{PickBehaviour, RecordingHost};

    use crate::runtime::clock::FakeClock;

    /// A state that may start and take requests, whose gadget may pick a
    /// file (and read none) through a host that answers the panel as
    /// `script` says.
    fn state_that_picks(
        collector: &Collector,
        script: impl IntoIterator<Item = PickBehaviour>,
        pick: bool,
    ) -> (
        GadgetState,
        Arc<RecordingHost>,
        std::sync::mpsc::Receiver<()>,
    ) {
        let tmp = std::env::temp_dir();
        let host = Arc::new(RecordingHost::rooted_at(&tmp));
        host.pick_script
            .lock()
            .expect("not poisoned")
            .extend(script);
        let (ready, completions) = std::sync::mpsc::channel();
        let ready = std::sync::Mutex::new(ready);
        let mut state = state_with_console(collector);
        state.request_access = RequestAccess {
            start: true,
            take: true,
            cancel: true,
        };
        state.current_owner = Some(RequestOwner::Gadget);
        state.requests = Some(Arc::new(RequestTable::new(
            Arc::new(AtomicU64::new(0)),
            FakeClock::new(),
            move |_| {
                ready
                    .lock()
                    .expect("never poisoned")
                    .send(())
                    .expect("the test listens");
            },
        )));
        let cap = FilesystemCap::new(&[], &ParseTimeResolver).expect("no patterns compile");
        let cap = if pick {
            cap.with_file_picker(host.clone())
        } else {
            cap
        };
        edit_caps(&mut state, |caps| caps.filesystem = Some(Arc::new(cap)));
        (state, host, completions)
    }

    fn wait_for(completions: &std::sync::mpsc::Receiver<()>) {
        completions
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the pick completes");
    }

    fn file(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().canonicalize().expect("canonical").join(name);
        std::fs::write(&path, bytes).expect("write");
        path
    }

    fn txt_gz() -> Vec<String> {
        vec!["txt".into(), "gz".into()]
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_chosen_file_arrives_as_a_reader_of_exactly_that_file() {
        let collector = Collector::new(true);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = file(&dir, "de-en.txt", b"0123456789");
        let (mut state, _host, completions) =
            state_that_picks(&collector, [PickBehaviour::Choose(path)], true);

        let id = state.start_pick_file(txt_gz()).expect("starts");
        wait_for(&completions);
        let picked = state
            .take_pick_file(id)
            .expect("no trap")
            .expect("the outcome is ready")
            .expect("a good pick")
            .expect("a file");

        assert_eq!(picked.name, "de-en.txt");
        assert_eq!(
            state.size_bytes(Resource::new_borrow(picked.reader.rep())),
            10
        );
        let part = state
            .read_at(Resource::new_borrow(picked.reader.rep()), 2, 3)
            .expect("reads");
        assert_eq!(part, b"234");
        assert_eq!(state.file_reader_reps, [picked.reader.rep()]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_end_of_the_instance_closes_a_picked_reader() {
        let collector = Collector::new(true);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = file(&dir, "a.txt", b"x");
        let (mut state, _host, completions) =
            state_that_picks(&collector, [PickBehaviour::Choose(path)], true);
        let id = state.start_pick_file(txt_gz()).expect("starts");
        wait_for(&completions);
        let picked = state
            .take_pick_file(id)
            .expect("no trap")
            .expect("ready")
            .expect("good")
            .expect("a file");

        state.drain_file_readers();

        assert!(state.file_reader_reps.is_empty());
        assert!(
            state
                .wasi_table
                .get::<FileReaderEntry>(&Resource::new_borrow(picked.reader.rep()))
                .is_err()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_cancelled_panel_is_ok_none() {
        let collector = Collector::new(true);
        let (mut state, _host, completions) =
            state_that_picks(&collector, [PickBehaviour::Cancel], true);

        let id = state.start_pick_file(txt_gz()).expect("starts");
        wait_for(&completions);

        assert!(matches!(
            state.take_pick_file(id).expect("no trap"),
            Some(Ok(None))
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_wrong_extension_arrives_as_the_users_sentence_and_is_recorded() {
        let collector = Collector::new(true);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = file(&dir, "notes.pdf", b"x");
        let (mut state, _host, completions) =
            state_that_picks(&collector, [PickBehaviour::Choose(path)], true);

        let id = state.start_pick_file(txt_gz()).expect("starts");
        wait_for(&completions);
        let outcome = state.take_pick_file(id).expect("no trap").expect("ready");

        assert!(
            matches!(&outcome, Err(PickError::WrongExtension(text))
                if text == "notes.pdf is not a .txt or .gz file"),
            "{outcome:?}"
        );
        let records = failures(&collector, "gadget.cap.filesystem");
        assert_eq!(records.len(), 1);
        assert!(
            records[0].message.starts_with("pick_file failed"),
            "{records:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_panel_that_could_not_be_shown_arrives_as_other() {
        let collector = Collector::new(true);
        let (mut state, _host, completions) =
            state_that_picks(&collector, [PickBehaviour::Fail("no display".into())], true);

        let id = state.start_pick_file(txt_gz()).expect("starts");
        wait_for(&completions);
        let outcome = state.take_pick_file(id).expect("no trap").expect("ready");

        assert!(
            matches!(&outcome, Err(PickError::Other(text)) if text == "the file panel failed: no display"),
            "{outcome:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_chosen_directory_arrives_as_other() {
        let collector = Collector::new(true);
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir
            .path()
            .canonicalize()
            .expect("canonical")
            .join("folder.txt");
        std::fs::create_dir(&folder).expect("mkdir");
        let (mut state, _host, completions) =
            state_that_picks(&collector, [PickBehaviour::Choose(folder)], true);

        let id = state.start_pick_file(txt_gz()).expect("starts");
        wait_for(&completions);
        let outcome = state.take_pick_file(id).expect("no trap").expect("ready");

        assert!(matches!(&outcome, Err(PickError::Other(_))), "{outcome:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_gadget_without_the_pick_grant_is_denied_and_no_panel_opens() {
        let collector = Collector::new(true);
        let (mut state, host, _completions) = state_that_picks(&collector, [], false);

        let error = state.start_pick_file(txt_gz()).expect_err("no grant");

        assert!(
            matches!(&error, StartError::Denied(text) if text.contains("pick")),
            "{error:?}"
        );
        assert!(host.calls().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_gadget_with_no_filesystem_capability_is_denied() {
        let collector = Collector::new(true);
        let (mut state, host, _completions) = state_that_picks(&collector, [], false);
        edit_caps(&mut state, |caps| caps.filesystem = None);

        let error = state.start_pick_file(txt_gz()).expect_err("no capability");

        assert!(matches!(error, StartError::Denied(_)), "{error:?}");
        assert!(host.calls().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_pick_outside_a_call_that_may_start_requests_is_refused() {
        let collector = Collector::new(true);
        let (mut state, host, _completions) =
            state_that_picks(&collector, [PickBehaviour::Cancel], true);
        state.request_access = RequestAccess::NONE;

        let error = state.start_pick_file(txt_gz()).expect_err("not in a call");

        assert!(matches!(error, StartError::NotInCall), "{error:?}");
        assert!(host.calls().is_empty(), "no panel opened");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_pick_is_busy_while_the_panel_is_open() {
        let collector = Collector::new(true);
        let (mut state, host, _completions) =
            state_that_picks(&collector, [PickBehaviour::Hold], true);
        state.start_pick_file(txt_gz()).expect("the first opens");

        let error = state
            .start_pick_file(txt_gz())
            .expect_err("a panel is open");

        assert!(
            matches!(&error, StartError::Busy(text) if text == "a file panel is open already"),
            "{error:?}"
        );
        assert_eq!(host.calls().len(), 1, "no second panel opened");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_pick_the_gadget_cancelled_keeps_the_panel_open_until_the_user_answers() {
        use bindings::torchsnap::host::requests::Host as RequestsHost;
        let collector = Collector::new(true);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = file(&dir, "a.txt", b"x");
        let (mut state, host, completions) = state_that_picks(
            &collector,
            [PickBehaviour::Hold, PickBehaviour::Choose(path)],
            true,
        );
        let id = state.start_pick_file(txt_gz()).expect("the first opens");

        RequestsHost::cancel(&mut state, id);
        let error = state
            .start_pick_file(txt_gz())
            .expect_err("the panel is still up");
        assert!(matches!(error, StartError::Busy(_)), "{error:?}");

        // The user closes the stale panel; its answer is thrown away.
        let stale = host.held_panels.lock().expect("not poisoned").remove(0);
        stale.send(Ok(None)).expect("the cap still listens");
        let second = loop {
            match state.start_pick_file(txt_gz()) {
                Ok(second) => break second,
                Err(StartError::Busy(_)) => tokio::task::yield_now().await,
                Err(other) => panic!("{other:?}"),
            }
        };
        wait_for(&completions);
        assert!(
            state
                .take_pick_file(second)
                .expect("no trap")
                .expect("ready")
                .expect("good")
                .is_some()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn taking_an_outcome_that_is_not_there_answers_none() {
        let collector = Collector::new(true);
        let (mut state, _host, _completions) = state_that_picks(&collector, [], true);

        assert!(state.take_pick_file(99).expect("no trap").is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_pick_outcome_is_not_taken_by_another_kind_of_take() {
        let collector = Collector::new(true);
        let (mut state, _host, completions) =
            state_that_picks(&collector, [PickBehaviour::Cancel], true);
        let id = state.start_pick_file(txt_gz()).expect("starts");
        wait_for(&completions);

        // `take` of the http interface asks for an http outcome.
        let taken = bindings::torchsnap::host::http::Host::take(&mut state, id);

        assert!(taken.is_none());
        assert!(state.take_pick_file(id).expect("no trap").is_some());
    }
}
