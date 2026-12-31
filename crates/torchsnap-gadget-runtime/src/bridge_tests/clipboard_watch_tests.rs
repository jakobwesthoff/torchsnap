// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget that hears of the user's copies, over the fixture
//! `clipboard-watch-gadget`. The fixture writes what it hears to the
//! clipboard cap of the test, which can hold a write and so the call.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use super::super::*;
use super::support::*;
use torchsnap_base::console::testing::quiet_console;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::caps::{ClipboardWatchCap, DarkModeCap, ProvisionedCaps};
use torchsnap_gadget_services::clipboard_watch::ClipboardWatchService;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;
use torchsnap_gadget_services::host_api::clipboard::{ClipContent, ClipboardChange, ContentOrigin};
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatusStore, HostNotes};
use torchsnap_gadget_services::host_api::host::HostServices;
use torchsnap_gadget_services::host_api::host::testing::RecordingHost;
use torchsnap_gadget_ui::Effect;

/// Ends a test that hangs; never reached otherwise.
const HANGING: Duration = Duration::from_secs(10);

struct Rig {
    bridge: Arc<WasmGadgetBridge>,
    host: Arc<RecordingHost>,
    service: Arc<ClipboardWatchService>,
    /// The effects of the gadget's calls.
    applied: Receiver<Applied>,
    /// What the fixture reported and no `said` has handed out yet.
    lines: std::cell::RefCell<std::collections::VecDeque<String>>,
    status: Arc<GadgetStatusStore>,
    _dir: tempfile::TempDir,
}

/// The fixture, not enabled yet.
fn rig_with(host: RecordingHost) -> Rig {
    rig_linked(host, |links| links)
}

/// [`rig_with`] with `change` applied to the bridge's links.
fn rig_linked(host: RecordingHost, change: impl FnOnce(HostLinks) -> HostLinks) -> Rig {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = Arc::new(host);
    let services = Arc::clone(&host) as Arc<dyn HostServices>;
    let service = ClipboardWatchService::new(Arc::clone(&services));
    let caps = Arc::new(ProvisionedCaps {
        clipboard_watch: Some(Arc::new(ClipboardWatchCap::new(
            Arc::clone(&service),
            gid("clipboard-watch-gadget"),
        ))),
        dark_mode: Some(Arc::new(DarkModeCap::new(services))),
        ..test_caps_inner()
    });
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join("clipboard-watch-gadget"))
            .expect("open the fixture"),
    );
    let manifest = source.manifest().clone();
    let compile_cache = shared_compile_cache(&source);
    let status = Arc::new(GadgetStatusStore::default());
    let (effects, applied) = recording_sink();
    let links = change(HostLinks {
        notes: HostNotes::new(
            &gid("clipboard-watch-gadget"),
            Arc::clone(&status),
            quiet_console(),
        ),
        effects,
        ..unheard_links(&source, quiet_console())
    });
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        links,
        source,
        dir.path(),
        compile_cache,
        caps,
    )
    .expect("bridge construction");
    Rig {
        bridge: Arc::new(bridge),
        host,
        service,
        applied,
        lines: std::cell::RefCell::default(),
        status,
        _dir: dir,
    }
}

/// The fixture, enabled, with the watch open.
fn watching_rig() -> Rig {
    let rig = rig_with(RecordingHost::default());
    rig.enable();
    rig
}

/// A call of the gadget that waits where it reads dark mode.
struct Hold {
    entered: Receiver<()>,
    release: Sender<()>,
}

impl Hold {
    fn wait_until_entered(&self) {
        self.entered
            .recv_timeout(HANGING)
            .expect("the call gets there");
    }

    fn release(self) {
        self.release.send(()).expect("the call waits");
    }
}

impl Rig {
    fn enable(&self) {
        Gadget::enable(&*self.bridge).expect("the fixture enables");
        self.wait_until_watching(true);
    }

    fn wait_until_watching(&self, watching: bool) {
        assert!(
            self.host.wait_until_watching(watching, HANGING),
            "watching should be {watching}"
        );
    }

    fn copy(&self, text: &str) {
        self.host
            .copy(change(vec![ClipContent::Text(text.to_owned())]));
    }

    fn act(&self, item: &str) {
        Gadget::settings_action(&*self.bridge, item, None).expect("the action runs");
    }

    /// The next line the fixture reported.
    fn said(&self) -> String {
        let mut lines = self.lines.borrow_mut();
        while lines.is_empty() {
            let (_, _, effects) = self
                .applied
                .recv_timeout(HANGING)
                .expect("the fixture reports");
            lines.extend(effects.into_iter().filter_map(|effect| match effect {
                Effect::ReportProblem(line) => Some(line),
                _ => None,
            }));
        }
        lines.pop_front().expect("a line")
    }

    /// Holds the next call that reads dark mode.
    fn hold_next_read(&self) -> Hold {
        let (tell, entered) = channel();
        let (release, held) = channel::<()>();
        let mut armed = Some((tell, held));
        *self.host.on_dark_mode_read.lock().expect("not poisoned") = Some(Box::new(move || {
            if let Some((tell, held)) = armed.take() {
                tell.send(()).expect("the test listens");
                held.recv_timeout(HANGING).expect("the test releases");
            }
        }));
        Hold { entered, release }
    }
}

fn change(contents: Vec<ClipContent>) -> ClipboardChange {
    ClipboardChange {
        contents,
        origin: ContentOrigin::default(),
    }
}

#[test]
fn a_copy_reaches_the_gadget_with_every_format_and_its_marks() {
    let rig = watching_rig();

    rig.host.copy(ClipboardChange {
        contents: vec![
            ClipContent::Text("t".to_owned()),
            ClipContent::Files(vec!["/a".into(), "/b c".into()]),
            ClipContent::Html("<b>t</b>".to_owned()),
            ClipContent::Rtf("{t}".to_owned()),
            ClipContent::Image(b"\x89PNG\r\n\x1a\n".to_vec()),
        ],
        origin: ContentOrigin {
            transient: true,
            auto_generated: true,
            source_app: Some("app".to_owned()),
            ..ContentOrigin::default()
        },
    });

    assert_eq!(rig.said(), "call");
    assert_eq!(
        rig.said(),
        "Text=t;Files=/a,/b c;Html=<b>t</b>;Rtf={t};Image=8 bytes;transient;auto;app"
    );
}

#[test]
fn copies_made_during_a_slow_call_arrive_in_order() {
    let rig = watching_rig();
    let hold = rig.hold_next_read();
    rig.copy("0");
    hold.wait_until_entered();

    for text in ["1", "2", "3"] {
        rig.copy(text);
    }
    hold.release();

    let mut texts = Vec::new();
    // Four events, of which the later ones find nothing left.
    let mut calls = 0;
    while calls < 4 {
        let line = rig.said();
        if line == "call" {
            calls += 1;
        } else {
            texts.push(line);
        }
    }
    assert_eq!(texts, ["Text=0;", "Text=1;", "Text=2;", "Text=3;"]);
}

#[test]
fn a_copy_is_settled_when_its_call_returns_and_a_later_one_is_not() {
    let rig = watching_rig();
    rig.act("skip");
    let hold = rig.hold_next_read();
    rig.copy("left");
    hold.wait_until_entered();
    // Arrives during the call that leaves its copy.
    rig.copy("meanwhile");
    hold.release();

    assert_eq!(rig.said(), "call");
    assert_eq!(rig.said(), "call");
    assert_eq!(rig.said(), "Text=meanwhile;");
}

#[test]
fn a_call_with_two_events_settles_both_copies() {
    let rig = watching_rig();
    rig.act("skip");
    rig.act("skip");
    let hold = rig.hold_next_read();
    let held = {
        let bridge = Arc::clone(&rig.bridge);
        std::thread::spawn(move || {
            Gadget::settings_action(&*bridge, "hold", None).expect("the action runs");
        })
    };
    hold.wait_until_entered();
    // Both events queue behind the held call and reach the gadget in one.
    rig.copy("a");
    rig.copy("b");
    hold.release();
    held.join().expect("the action returns");
    assert_eq!(rig.said(), "call");
    assert_eq!(rig.said(), "call");

    rig.copy("c");

    assert_eq!(rig.said(), "call");
    assert_eq!(rig.said(), "Text=c;");
}

#[test]
fn a_list_without_the_entry_ends_the_watch_and_the_entry_starts_it_again() {
    let rig = watching_rig();

    rig.act("deaf");
    rig.wait_until_watching(false);
    rig.copy("paused");
    rig.act("listen");
    rig.wait_until_watching(true);
    rig.copy("after");

    assert_eq!(rig.said(), "call");
    assert_eq!(rig.said(), "Text=after;");
}

#[test]
fn turning_the_gadget_off_while_copies_arrive_ends_in_time() {
    let rig = watching_rig();
    let (stop, stopped) = channel::<()>();
    let (copied, first_copy) = channel();
    let copying = {
        let host = Arc::clone(&rig.host);
        std::thread::spawn(move || {
            while matches!(
                stopped.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            ) {
                host.copy(change(vec![ClipContent::Text("x".to_owned())]));
                torchsnap_base::best_effort::discard(
                    copied.send(()),
                    "the test listens for the first copy only",
                );
                std::thread::yield_now();
            }
        })
    };
    // Not for a report of the gadget: copies made faster than it takes them
    // keep its first call going.
    first_copy.recv_timeout(HANGING).expect("a copy is made");

    // A watch that cannot close leaves the copying thread and the host's
    // watch locked, so all of the shutdown has the time bound.
    let bridge = Arc::clone(&rig.bridge);
    let host = Arc::clone(&rig.host);
    finishes_within_ten_seconds(move || {
        Gadget::disable(&*bridge);
        assert!(host.wait_until_watching(false, HANGING), "the watch closes");
        drop(stop);
        copying.join().expect("copies");
    });
}

#[test]
fn a_crash_loses_the_gadgets_waiting_copies_and_the_next_enable_subscribes_again() {
    let (crashed, crash) = channel();
    let crashed = Mutex::new(crashed);
    let rig = rig_linked(RecordingHost::default(), |links| HostLinks {
        crash_hook: Arc::new(move |_cause, _op| {
            let sender = crashed.lock().expect("not poisoned");
            sender.send(()).expect("the test listens");
            true
        }),
        ..links
    });
    rig.enable();
    let other = ClipboardWatchCap::new(Arc::clone(&rig.service), gid("other"));
    let others = other.subscribe(
        torchsnap_gadget_services::host_api::gadget_contract::HostLinks::unheard(
            &gid("other"),
            torchsnap_base::console::testing::quiet_console(),
        )
        .notes,
        Arc::new(|_| {}),
    );
    rig.act("trap");
    // A call that traps reports nothing.
    rig.copy("fatal");

    // Its own subscription ends with the watch still open for the other
    // one, which keeps the copy.
    crash.recv_timeout(HANGING).expect("the gadget crashes");
    assert!(other.take().is_some(), "the other gadget still gets it");
    // With that one gone, the watch ends unless the crashed gadget still
    // subscribes.
    drop(others);
    rig.wait_until_watching(false);

    rig.enable();
    rig.copy("after");
    assert_eq!(rig.said(), "call");
    assert_eq!(rig.said(), "Text=after;");
}

#[test]
fn a_watch_that_cannot_start_leaves_the_gadget_running_with_a_note() {
    let host = RecordingHost::default();
    *host.watch_error.lock().expect("not poisoned") = Some("no display".to_owned());
    let rig = rig_with(host);
    let mut statuses = rig.status.subscribe();

    Gadget::enable(&*rig.bridge).expect("the fixture enables");

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime");
    let noted = runtime.block_on(async {
        tokio::time::timeout(
            HANGING,
            statuses.wait_for(|statuses| format!("{statuses:?}").contains("no display")),
        )
        .await
        .is_ok()
    });
    assert!(noted, "the note says why");
    // The gadget still answers.
    rig.act("deaf");
}
