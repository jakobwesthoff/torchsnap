// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use torchsnap_base::blob::{ReadBounds, read_all};
use torchsnap_base::console::Collector;
use torchsnap_gadget_ui::limits::{MAX_CHANGE_BYTES, MAX_FILE_LIST_BYTES};

use super::*;
use crate::host_api::clipboard::{ContentOrigin, ImageFormat};
use crate::host_api::gadget_status::{GadgetStatusStore, notes_of};
use crate::host_api::host::testing::RecordingHost;

/// How long a call that must not wait for anything may take.
const TIME_LIMIT: Duration = Duration::from_secs(10);

fn gid(id: &str) -> GadgetId {
    GadgetId::new(id).expect("a valid id")
}

struct Rig {
    host: Arc<RecordingHost>,
    service: Arc<ClipboardWatchService>,
    status: Arc<GadgetStatusStore>,
}

fn rig() -> Rig {
    rig_with_bounds(MAX_CHANGE_BYTES, MAX_FILE_LIST_BYTES)
}

/// The service with bounds small enough for a test to reach.
fn rig_with_bounds(waiting_bound: u64, file_list_bound: u64) -> Rig {
    let host = Arc::new(RecordingHost::default());
    let service = ClipboardWatchService::with_bounds(
        Arc::clone(&host) as Arc<dyn SystemServices>,
        waiting_bound,
        file_list_bound,
    );
    Rig {
        host,
        service,
        status: Arc::default(),
    }
}

/// A subscription and the numbers it was told.
struct Listener {
    subscription: ClipboardSubscription,
    heard: Arc<Mutex<Vec<u64>>>,
}

impl Listener {
    fn heard(&self) -> Vec<u64> {
        self.heard.lock().expect("not poisoned").clone()
    }
}

/// Notes about `id` that nobody reads.
fn quiet_notes(id: &str) -> HostNotes {
    HostNotes::new(
        &gid(id),
        Arc::default(),
        torchsnap_base::console::testing::quiet_console(),
    )
}

impl Rig {
    /// Subscribes `id` and brings the watch up to date on this thread, so a
    /// test does not wait for the pool.
    fn listen(&self, id: &str) -> Listener {
        let heard: Arc<Mutex<Vec<u64>>> = Arc::default();
        let into = Arc::clone(&heard);
        let console = Collector::new(true).log().for_gadget(id);
        let notes = HostNotes::new(&gid(id), Arc::clone(&self.status), console);
        let subscription = self.service.subscribe(
            gid(id),
            notes,
            Arc::new(move |number| into.lock().expect("not poisoned").push(number)),
        );
        self.service.update_watch();
        Listener {
            subscription,
            heard,
        }
    }

    fn end(&self, listener: Listener) {
        drop(listener.subscription);
        self.service.update_watch();
    }

    fn take(&self, id: &str) -> Option<Arc<SharedChange>> {
        self.service.take(&gid(id))
    }

    fn take_text(&self, id: &str) -> Option<String> {
        self.take(id).map(|change| text_of(&change.contents[0]))
    }

    fn opens(&self) -> usize {
        let calls = self.host.calls();
        calls
            .iter()
            .filter(|call| *call == "watch_clipboard")
            .count()
    }
}

fn change(contents: Vec<ClipContent>) -> ClipboardChange {
    ClipboardChange {
        contents,
        origin: ContentOrigin::default(),
    }
}

fn text(text: &str) -> ClipboardChange {
    change(vec![ClipContent::Text(text.to_owned())])
}

fn bytes_of(item: &SharedItem) -> Vec<u8> {
    let bounds = ReadBounds {
        deadline: std::time::Instant::now() + TIME_LIMIT,
        abort: None,
    };
    read_all(&*item.content, &bounds).expect("a copy in memory reads")
}

fn text_of(item: &SharedItem) -> String {
    String::from_utf8(bytes_of(item)).expect("text")
}

#[test]
fn the_watch_is_open_while_somebody_subscribes() {
    let rig = rig();
    assert!(!rig.host.watching());

    let first = rig.listen("first");
    let second = rig.listen("second");
    assert!(rig.host.watching());
    assert_eq!(rig.opens(), 1);

    rig.end(first);
    assert!(rig.host.watching());
    rig.end(second);
    assert!(!rig.host.watching());
}

#[test]
fn one_copy_reaches_two_gadgets_as_the_same_content() {
    let rig = rig();
    let first = rig.listen("first");
    let second = rig.listen("second");

    rig.host.copy(text("shared"));

    let one = rig.take("first").expect("a copy waits");
    let other = rig.take("second").expect("a copy waits");
    assert!(Arc::ptr_eq(&one, &other));
    assert_eq!(Arc::strong_count(&one), 2, "the service holds it no longer");
    assert_eq!(first.heard(), second.heard());
    assert_eq!(first.heard().len(), 1);
}

#[test]
fn a_copy_carries_its_formats_and_marks() {
    let rig = rig();
    let _listener = rig.listen("first");

    rig.host.copy(ClipboardChange {
        contents: vec![
            ClipContent::Text("plain".to_owned()),
            ClipContent::Html("<b>x</b>".to_owned()),
            ClipContent::Rtf("{}".to_owned()),
            ClipContent::Files(vec![PathBuf::from("/a"), PathBuf::from("/b c")]),
            ClipContent::Image {
                format: ImageFormat::Png,
                bytes: b"png".to_vec(),
            },
        ],
        origin: ContentOrigin {
            transient: true,
            auto_generated: true,
            source_app: Some("com.example".to_owned()),
            ..ContentOrigin::default()
        },
    });

    let copy = rig.take("first").expect("a copy waits");
    let contents: Vec<(ClipFormat, Vec<u8>)> = copy
        .contents
        .iter()
        .map(|item| (item.format.clone(), bytes_of(item)))
        .collect();
    assert_eq!(
        contents,
        [
            (ClipFormat::Text, b"plain".to_vec()),
            (ClipFormat::Html, b"<b>x</b>".to_vec()),
            (ClipFormat::Rtf, b"{}".to_vec()),
            (ClipFormat::Files, b"/a\0/b c".to_vec()),
            (ClipFormat::Image(ImageFormat::Png), b"png".to_vec()),
        ]
    );
    assert!(copy.transient);
    assert!(copy.auto_generated);
    assert_eq!(copy.source_app.as_deref(), Some("com.example"));
}

#[cfg(unix)]
#[test]
fn a_file_list_with_a_path_that_is_not_utf_8_is_left_out() {
    use std::os::unix::ffi::OsStringExt;

    let rig = rig();
    let listener = rig.listen("first");
    let odd = PathBuf::from(std::ffi::OsString::from_vec(vec![b'/', 0xff]));

    rig.host
        .copy(change(vec![ClipContent::Files(vec![odd.clone()])]));
    rig.host.copy(change(vec![
        ClipContent::Text("x".to_owned()),
        ClipContent::Files(vec![PathBuf::from("/a"), odd]),
    ]));

    // The first copy has no format left, so only the second is reported.
    assert_eq!(listener.heard().len(), 1);
    let copy = rig.take("first").expect("a copy waits");
    let formats: Vec<ClipFormat> = copy
        .contents
        .iter()
        .map(|item| item.format.clone())
        .collect();
    assert_eq!(formats, [ClipFormat::Text]);
}

#[test]
fn each_of_the_two_marks_arrives_as_its_own() {
    let rig = rig();
    let _listener = rig.listen("first");

    for (transient, auto_generated) in [(true, false), (false, true)] {
        rig.host.copy(ClipboardChange {
            contents: vec![ClipContent::Text("marked".to_owned())],
            origin: ContentOrigin {
                transient,
                auto_generated,
                ..ContentOrigin::default()
            },
        });
        let copy = rig.take("first").expect("a copy waits");
        assert_eq!(
            (copy.transient, copy.auto_generated),
            (transient, auto_generated)
        );
    }
}

#[test]
fn a_copy_in_no_format_a_gadget_takes_is_only_a_debug_record() {
    let rig = rig();
    let _listener = rig.listen("first");

    let records = torchsnap_test_support::log_capture::capture(|| {
        rig.host.copy(change(Vec::new()));
    });

    let passed_over: Vec<_> = records
        .iter()
        .filter(|record| record.message.contains("no format a gadget can take"))
        .map(|record| record.level)
        .collect();
    assert_eq!(passed_over, [log::Level::Debug], "{records:?}");
}

#[test]
fn a_list_of_files_past_its_bound_is_left_out() {
    const BOUND: u64 = 8;
    let rig = rig_with_bounds(MAX_CHANGE_BYTES, BOUND);
    let _listener = rig.listen("first");
    // One path, whose bytes are the whole list.
    let list = |bytes: u64| {
        let path = format!("/{}", "a".repeat(bytes as usize - 1));
        change(vec![
            ClipContent::Text("x".to_owned()),
            ClipContent::Files(vec![PathBuf::from(path)]),
        ])
    };

    let records = torchsnap_test_support::log_capture::capture(|| {
        rig.host.copy(list(BOUND + 1));
    });
    rig.host.copy(list(BOUND));

    let formats = |copy: Arc<SharedChange>| -> Vec<ClipFormat> {
        copy.contents
            .iter()
            .map(|item| item.format.clone())
            .collect()
    };
    let longer = rig.take("first").expect("a copy waits");
    assert_eq!(formats(longer), [ClipFormat::Text]);
    let at_the_bound = rig.take("first").expect("a copy waits");
    assert_eq!(formats(at_the_bound), [ClipFormat::Text, ClipFormat::Files]);
    let warnings: Vec<&str> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    // The line names the bound it was given, in whole MiB, so the test's
    // small one reads as 0.
    let named = BOUND / (1024 * 1024);
    assert_eq!(
        warnings,
        [format!(
            "Left out the copied files: their list is over {named} MiB"
        )]
    );
}

/// The other tests bring the watch up to date on their own thread. Here the
/// service does it, on the blocking pool.
#[test]
fn subscribing_opens_the_watch_and_dropping_the_subscription_closes_it() {
    let rig = rig();
    let wait_until = |watching: bool| {
        let started = std::time::Instant::now();
        while rig.host.watching() != watching {
            assert!(
                started.elapsed() < TIME_LIMIT,
                "the watch did not follow: watching should be {watching}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    let subscription = rig
        .service
        .subscribe(gid("first"), quiet_notes("first"), Arc::new(|_| {}));
    wait_until(true);
    drop(subscription);
    wait_until(false);
}

#[test]
fn a_subscription_that_was_replaced_ends_nothing_when_it_is_dropped() {
    let rig = rig();
    let earlier = rig.listen("first");
    let later = rig.listen("first");

    drop(earlier);
    rig.host.copy(text("after"));

    assert!(rig.take("first").is_some(), "the later one still hears");
    drop(later);
}

#[test]
fn own_writes_and_concealed_copies_reach_nobody() {
    let rig = rig();
    let listener = rig.listen("first");

    for origin in [
        ContentOrigin {
            own_write: true,
            ..ContentOrigin::default()
        },
        ContentOrigin {
            concealed: true,
            ..ContentOrigin::default()
        },
    ] {
        rig.host.copy(ClipboardChange {
            contents: vec![ClipContent::Text("secret".to_owned())],
            origin,
        });
    }

    assert!(listener.heard().is_empty());
    assert!(rig.take("first").is_none());
    rig.host.copy(text("next"));
    assert_eq!(rig.take_text("first").as_deref(), Some("next"));
}

#[test]
fn a_settled_gadget_holds_no_copy_back() {
    let rig = rig();
    let _taker = rig.listen("taker");
    let idle = rig.listen("idle");

    rig.host.copy(text("copy"));
    let copy = rig.take("taker").expect("a copy waits");
    assert_eq!(Arc::strong_count(&copy), 2, "the queue still holds it");

    rig.service.settle(&gid("idle"), idle.heard()[0]);

    assert_eq!(Arc::strong_count(&copy), 1);
    assert!(rig.take("idle").is_none());
}

#[test]
fn the_log_line_of_a_dropped_copy_names_the_gadget_that_misses_it() {
    // Room for one of the two copies.
    let rig = rig_with_bounds(8, MAX_FILE_LIST_BYTES);
    let _taker = rig.listen("has-taken");
    let _idle = rig.listen("still-waits");
    let large = || {
        change(vec![ClipContent::Image {
            format: ImageFormat::Png,
            bytes: vec![0; 5],
        }])
    };
    rig.host.copy(large());
    assert!(rig.take("has-taken").is_some());

    let records = torchsnap_test_support::log_capture::capture(|| rig.host.copy(large()));

    let dropped: Vec<&str> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(
        dropped,
        ["Dropped a waiting clipboard copy to stay within the bound; missed by: still-waits"]
    );
}

#[test]
fn a_gadget_that_left_gets_nothing_that_waited() {
    let rig = rig();
    let first = rig.listen("first");
    rig.host.copy(text("before"));
    let waiting = Arc::downgrade(&rig.take("first").expect("a copy waits"));
    assert!(waiting.upgrade().is_none());

    rig.host.copy(text("unread"));
    rig.end(first);
    // A copy that was on its way when the last subscription ended.
    rig.service.deliver(text("late"));

    let again = rig.listen("first");
    assert!(rig.take("first").is_none());
    assert!(again.heard().is_empty());
    rig.host.copy(text("after"));
    assert_eq!(rig.take_text("first").as_deref(), Some("after"));
}

#[test]
fn a_watch_that_cannot_start_is_noted_until_one_does() {
    let rig = rig();
    *rig.host.watch_error.lock().expect("not poisoned") = Some("no clipboard here".to_owned());
    let note = (
        HostNoteKind::ClipboardWatch,
        "Torchsnap cannot watch the clipboard: no clipboard here".to_owned(),
    );

    let gone = rig.listen("gone");
    assert_eq!(
        notes_of(&rig.status, &gid("gone")),
        std::slice::from_ref(&note)
    );
    rig.end(gone);
    assert!(notes_of(&rig.status, &gid("gone")).is_empty());

    let _first = rig.listen("first");
    let _second = rig.listen("second");
    assert!(notes_of(&rig.status, &gid("gone")).is_empty());
    assert_eq!(
        notes_of(&rig.status, &gid("first")),
        std::slice::from_ref(&note)
    );
    assert_eq!(notes_of(&rig.status, &gid("second")), [note]);

    *rig.host.watch_error.lock().expect("not poisoned") = None;
    let _third = rig.listen("third");

    assert!(rig.host.watching());
    for id in ["first", "second", "third"] {
        assert!(notes_of(&rig.status, &gid(id)).is_empty(), "{id}");
    }
}

#[test]
fn a_subscription_dropped_inside_the_callback_returns() {
    let rig = rig();
    let slot: Arc<Mutex<Option<ClipboardSubscription>>> = Arc::default();
    let inside = Arc::clone(&slot);
    let (dropped, was_dropped) = mpsc::channel();
    let subscription = rig.service.subscribe(
        gid("first"),
        quiet_notes("first"),
        Arc::new(move |_| {
            drop(inside.lock().expect("not poisoned").take());
            dropped.send(()).expect("the test waits");
        }),
    );
    *slot.lock().expect("not poisoned") = Some(subscription);
    rig.service.update_watch();

    let host = Arc::clone(&rig.host);
    std::thread::spawn(move || host.copy(text("copy")));

    was_dropped
        .recv_timeout(TIME_LIMIT)
        .expect("the drop returns");
}

#[test]
fn a_subscription_dropped_while_a_callback_runs_returns() {
    let rig = rig();
    let (running, is_running) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    let subscription = rig.service.subscribe(
        gid("first"),
        quiet_notes("first"),
        Arc::new(move |_| {
            running.send(()).expect("the test waits");
            // Ends the wait also when the test fails and drops `release`.
            released.lock().expect("not poisoned").iter().next();
        }),
    );
    rig.service.update_watch();
    let host = Arc::clone(&rig.host);
    std::thread::spawn(move || host.copy(text("copy")));
    is_running
        .recv_timeout(TIME_LIMIT)
        .expect("the callback runs");

    let (dropped, was_dropped) = mpsc::channel();
    std::thread::spawn(move || {
        drop(subscription);
        dropped.send(()).expect("the test waits");
    });

    was_dropped
        .recv_timeout(TIME_LIMIT)
        .expect("the drop returns while the callback runs");
    release.send(()).expect("the callback waits");
}

#[test]
fn every_copy_and_every_one_passed_over_is_recorded_without_its_content() {
    let rig = rig();
    let _listener = rig.listen("first");
    let secret = || vec![ClipContent::Text("hunter2".to_owned())];
    let from = |app: &str, concealed: bool, own_write: bool| {
        let mut copy = change(secret());
        copy.origin = ContentOrigin {
            own_write,
            concealed,
            source_app: Some(app.to_owned()),
            ..Default::default()
        };
        copy
    };

    let records = torchsnap_test_support::log_capture::capture(|| {
        rig.host.copy(from("editor", false, false));
        rig.host.copy(from("vault", true, false));
        rig.host.copy(from("torchsnap", false, true));
    });

    let found: Vec<_> = records
        .iter()
        .map(|record| (record.level, record.message.as_str(), record.fields.clone()))
        .collect();
    let field = |key: &str, value: &str| (key.to_owned(), value.to_owned());
    assert_eq!(
        found,
        [
            (
                log::Level::Debug,
                "Noticed a clipboard copy",
                vec![
                    field("formats", "Text"),
                    field("size_bytes", "7"),
                    field("source_app", "editor"),
                ],
            ),
            (
                log::Level::Debug,
                "Passed over a clipboard copy marked as secret",
                vec![field("source_app", "vault")],
            ),
        ]
    );
}
