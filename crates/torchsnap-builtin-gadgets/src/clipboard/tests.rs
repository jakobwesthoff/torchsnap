// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::test_rig::{FakeClipboard, caps_in};
use super::*;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::clipboard::ClipContent;

fn gadget_with_data_dir(data_dir: &std::path::Path) -> ClipboardGadget {
    gadget_over(data_dir, &Arc::default())
}

fn gadget_over(data_dir: &std::path::Path, clipboard: &Arc<FakeClipboard>) -> ClipboardGadget {
    ClipboardGadget::new(
        caps_in(data_dir),
        Arc::clone(clipboard) as Arc<dyn SystemClipboard>,
    )
}

fn opened_state(data_dir: &std::path::Path) -> Arc<SharedState> {
    Arc::new(SharedState::open(data_dir).expect("a fresh temp dir holds a database"))
}

fn text_capture(text: &str) -> formats::Capture {
    formats::Capture::new(vec![ClipContent::Text(text.to_owned())], None)
}

/// The gadget with `state` as if `enable()` had opened it, and the
/// notifies of its views recorded.
fn enabled(data_dir: &std::path::Path) -> (ClipboardGadget, Arc<std::sync::Mutex<Vec<String>>>) {
    let gadget = gadget_with_data_dir(data_dir);
    *gadget.state.lock().expect("state not poisoned") = Some(opened_state(data_dir));
    let notified: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let into = Arc::clone(&notified);
    gadget.views.bind(Arc::new(move |_session, text| {
        into.lock().expect("not poisoned").push(text.to_owned());
    }));
    (gadget, notified)
}

#[test]
fn catalog_entry_opens_the_history_view() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    let entries = Search::entries(&gadget);
    assert_eq!(entries.len(), 1);
    let primary = entries[0].actions.primary.as_ref().expect("primary action");

    let outcome = Search::execute(&gadget, &primary.command, None).expect("runs");
    assert_eq!(outcome, NativeOutcome::open_view("history"));
}

#[test]
fn a_command_the_gadget_never_listed_is_an_error_naming_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    let error = Search::execute(&gadget, "wipe", None).expect_err("no such command");

    assert_eq!(
        error.to_string(),
        "the clipboard gadget has no command \"wipe\""
    );
}

#[test]
fn the_shortcut_opens_the_history_view() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    let outcome = Gadget::handle_shortcut(&gadget, "open-clipboard", None).expect("runs");

    assert_eq!(outcome, NativeOutcome::open_view("history"));
}

#[test]
fn the_gadget_runs_the_history_view_before_it_is_enabled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    let ui = gadget.ui().expect("the clipboard has views");

    assert_eq!(
        ui.describe(),
        [torchsnap_gadget_ui::ViewInfo::new("history", None, false)]
    );
}

#[test]
fn enable_reports_a_database_that_cannot_be_opened() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("sql"),
        b"a file where the directory belongs",
    )
    .expect("write blocker file");

    let error = gadget_with_data_dir(dir.path())
        .enable()
        .expect_err("enable fails without a database");

    assert!(format!("{error:#}").contains("open clipboard database"));
}

#[test]
fn enable_fails_when_the_clipboard_cannot_be_watched() {
    let dir = tempfile::tempdir().expect("tempdir");
    let clipboard = Arc::new(FakeClipboard::default());
    clipboard.broken.store(true, Ordering::SeqCst);
    let gadget = gadget_over(dir.path(), &clipboard);

    let error = gadget
        .enable()
        .expect_err("enable fails without a clipboard");

    let chain = format!("{error:#}");
    assert!(chain.contains("start the clipboard watcher"), "{chain}");
    assert!(chain.contains("no clipboard here"), "{chain}");
    let not_enabled = gadget
        .stats("stats")
        .expect_err("a failed enable keeps no state");
    assert!(format!("{not_enabled:#}").contains("not enabled"));
}

#[test]
fn a_copy_is_recorded_while_the_gadget_is_enabled_and_only_then() {
    let dir = tempfile::tempdir().expect("tempdir");
    let clipboard = Arc::new(FakeClipboard::default());
    let gadget = gadget_over(dir.path(), &clipboard);

    gadget.enable().expect("enables");
    clipboard.copy_text("first");
    gadget.disable();
    clipboard.copy_text("while off");
    gadget.enable().expect("enables again");
    clipboard.copy_text("second");

    let history = gadget
        .state()
        .expect("enabled")
        .search_history(None)
        .expect("reads the history");
    let mut texts: Vec<_> = history
        .iter()
        .map(|entry| entry.display_text.as_str())
        .collect();
    texts.sort_unstable();
    assert_eq!(texts, ["first", "second"]);
    gadget.disable();
}

/// The end of the watch waits for the running callback, so `disable()` may
/// hold no lock the callback takes. Nothing joins the two threads: with a
/// deadlock they never end, and the test fails at its time limit.
#[test]
fn disable_during_a_change_waits_for_it_and_does_not_deadlock() {
    use std::sync::mpsc::channel;
    let limit = Duration::from_secs(10);
    let dir = tempfile::tempdir().expect("tempdir");
    let clipboard = Arc::new(FakeClipboard::default());
    let gadget = Arc::new(gadget_over(dir.path(), &clipboard));
    let (entered, change_is_running) = channel();
    let (open_gate, gate) = channel::<()>();
    let (disabled, is_disabled) = channel();
    let at_the_gate = Mutex::new((entered, gate));
    gadget.views.bind(Arc::new(move |_session, _text| {
        let (entered, gate) = &*at_the_gate.lock().expect("not poisoned");
        entered.send(()).expect("the test listens");
        gate.recv_timeout(limit).expect("the gate opens");
    }));
    gadget.enable().expect("enables");
    let state = gadget.state().expect("enabled");

    std::thread::spawn(move || clipboard.copy_text("copied"));
    change_is_running
        .recv_timeout(limit)
        .expect("the change runs");
    std::thread::spawn(move || {
        gadget.disable();
        disabled.send(()).expect("the test listens");
    });
    assert!(
        is_disabled.recv_timeout(Duration::from_millis(50)).is_err(),
        "disable returned during the change"
    );
    open_gate.send(()).expect("the change waits");
    is_disabled.recv_timeout(limit).expect("disable returns");

    assert_eq!(state.search_history(None).expect("reads").len(), 1);
}

#[test]
fn the_settings_page_before_enable_fails_instead_of_panicking() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    let stats = gadget.stats("stats").expect_err("no state before enable");
    assert!(format!("{stats:#}").contains("not enabled"));
    let clear = gadget
        .settings_action("clear-history", None)
        .expect_err("no state before enable");
    assert!(format!("{clear:#}").contains("not enabled"));
}

#[test]
fn the_gadget_returns_its_settings_page() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    assert_eq!(gadget.settings_page(), Some(settings_page::page()));
}

#[test]
fn settings_stats_answer_the_facts_of_the_statistics_block() {
    use torchsnap_gadget_ui_host::{Caps, FromWire, Root};
    let dir = tempfile::tempdir().expect("tempdir");
    let (gadget, _) = enabled(dir.path());

    let tree = gadget.stats("stats").expect("an enabled gadget answers");

    torchsnap_ui_kit::Primitive::<String>::from_wire(&tree, Root::Stats, &Caps::HOST)
        .expect("the host takes the statistics");
    let wire = tree.as_str();
    let total = wire.find("Total entries").expect("the total comes first");
    let storage = wire.find("Storage used").expect("the storage comes last");
    assert!(total < storage, "{wire}");
}

#[test]
fn settings_stats_are_set_in_the_statistics_size() {
    use torchsnap_gadget_ui_host::{Caps, FromWire, Root};
    use torchsnap_ui_kit::Primitive;
    use torchsnap_ui_kit::components::STATS_TEXT_SIZE;
    let dir = tempfile::tempdir().expect("tempdir");
    let (gadget, _) = enabled(dir.path());

    let tree = gadget.stats("stats").expect("an enabled gadget answers");

    let tree = Primitive::<String>::from_wire(&tree, Root::Stats, &Caps::HOST)
        .expect("the host takes the statistics");
    let mut sizes = Vec::new();
    tree.walk(&mut |node| {
        if let Primitive::Text(text) = node {
            sizes.push(text.size);
        }
    });
    assert!(!sizes.is_empty());
    assert!(
        sizes.iter().all(|size| *size == STATS_TEXT_SIZE),
        "{sizes:?}"
    );
}

#[test]
fn clearing_the_history_empties_it_and_reloads_the_open_views() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (gadget, notified) = enabled(dir.path());
    let state = gadget.state().expect("enabled");
    state
        .store_entry("e1", &text_capture("apple"))
        .expect("store an entry");

    gadget.previews.keep("e1", a_preview());

    let reply = gadget
        .settings_action("clear-history", None)
        .expect("an enabled gadget answers");

    assert_eq!(reply, SettingsActionReply::default());
    assert!(!gadget.previews.has_ready("e1"));
    assert!(state.search_history(None).expect("reads").is_empty());
    assert_eq!(
        *notified.lock().expect("not poisoned"),
        [r#"{"view":"history","message":"HistoryChanged"}"#.to_owned()]
    );
}

#[test]
fn the_settings_page_items_are_answered_by_their_ids() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (gadget, _) = enabled(dir.path());

    assert!(gadget.stats("stats").is_ok());
    let stats = gadget
        .stats("settings_stats")
        .expect_err("only the page's ids are items");
    assert!(
        format!("{stats:#}").contains("has no statistics \"settings_stats\""),
        "{stats:#}"
    );
    let clear = gadget
        .settings_action("clear_history", None)
        .expect_err("only the page's ids are items");
    assert!(
        format!("{clear:#}").contains("has no action \"clear_history\""),
        "{clear:#}"
    );
}

#[test]
fn disable_releases_the_database_and_the_previews() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (gadget, _) = enabled(dir.path());
    assert!(gadget.stats("stats").is_ok());
    gadget.previews.keep("e1", a_preview());

    gadget.disable();

    assert!(gadget.state.lock().expect("state not poisoned").is_none());
    assert!(gadget.stats("stats").is_err());
    assert!(!gadget.previews.has_ready("e1"));
}

fn a_preview() -> preview::Preview {
    preview::Preview {
        png: Arc::from(&b"png"[..]),
        width: 1,
        height: 1,
    }
}

/// The shortcut's answer opens the history on the lane a running
/// gadget's views get, and a copy the watcher stores reaches the open
/// session as a new tree.
#[test]
fn the_shortcut_opens_a_history_that_follows_new_copies() {
    use torchsnap_gadget_runtime::native_ui::NativeViews;
    use torchsnap_gadget_services::host_api::views::{OpenView, ViewMessage};
    use torchsnap_gadget_ui::Effect;

    let dir = tempfile::tempdir().expect("tempdir");
    let (gadget, _) = enabled(dir.path());
    let collector = torchsnap_base::console::Collector::new(true);
    let views = NativeViews::new(
        gadget.ui().expect("the clipboard has views"),
        &gid(PLUGIN_ID),
        collector.log().for_gadget(PLUGIN_ID),
    );
    views.start();
    let outcome = Gadget::handle_shortcut(&gadget, "open-clipboard", None).expect("runs");
    let [Effect::OpenView(request)] = &outcome.effects[..] else {
        panic!("one view to open, got {:?}", outcome.effects);
    };
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    views
        .sessions()
        .expect("a started gadget has sessions")
        .open(
            OpenView {
                surface: Default::default(),
                view: request.view.clone(),
                argument: request.argument.clone(),
                query: request.query.clone().unwrap_or_default(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    let mut next_keys = || {
        let message = torchsnap_base::runtime::block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(10), messages.recv())
                .await
                .expect("a message comes")
                .expect("the lane keeps the channel open")
        });
        let ViewMessage::Update { tree, .. } = message else {
            panic!("an update, got {message:?}");
        };
        let tree = tree.expect("a tree");
        torchsnap_gadget_ui_host::index::index(&tree.tree)
            .actionables
            .iter()
            .filter(|actionable| actionable.item)
            .map(|actionable| actionable.key.to_owned())
            .collect::<Vec<_>>()
    };
    assert!(next_keys().is_empty(), "the history starts empty");

    let capture = text_capture("copied");
    watcher::store_capture(&gadget.state().expect("enabled"), &capture, &gadget.views)
        .expect("stores");

    assert_eq!(next_keys().len(), 1, "the copy reached the open history");
    assert!(views.stop(std::time::Instant::now() + std::time::Duration::from_secs(10)));
}

#[test]
fn a_retention_below_one_day_counts_as_one_day() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    gadget.setting_changed("retention_days", serde_json::json!(0));

    assert_eq!(gadget.retention_days.load(Ordering::Relaxed), 1);
}

#[test]
fn an_oversized_retention_saturates_instead_of_wrapping_to_zero() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    gadget.setting_changed("retention_days", serde_json::json!(4_294_967_296u64));

    assert_eq!(gadget.retention_days.load(Ordering::Relaxed), u32::MAX);
}

#[test]
fn a_retention_in_range_is_used_as_is() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    gadget.setting_changed("retention_days", serde_json::json!(90));

    assert_eq!(gadget.retention_days.load(Ordering::Relaxed), 90);
}

#[test]
fn a_retention_that_is_not_a_whole_number_is_ignored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    for value in [
        serde_json::json!(-5),
        serde_json::json!("7"),
        serde_json::json!(1.5),
    ] {
        gadget.setting_changed("retention_days", value);
    }

    assert_eq!(gadget.retention_days.load(Ordering::Relaxed), 30);
}

// ----- the retention cleanup ----------------------------------------

use std::time::Duration;
use torchsnap_base::recurring::{ManualTime, Timers};
use torchsnap_storage::SqlValue;

/// Stores a text entry that was copied `days_ago` days ago.
fn store_entry_from(state: &SharedState, id: &str, days_ago: u32) {
    state
        .store_entry(id, &text_capture(id))
        .expect("stores the entry");
    state
        .sql
        .execute(
            "UPDATE clipboard_entries \
             SET captured_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?2) WHERE id = ?1",
            &[
                SqlValue::from(id),
                SqlValue::from(format!("-{days_ago} days")),
            ],
        )
        .expect("backdates the entry");
}

fn entry_ids(state: &SharedState) -> Vec<String> {
    let mut ids: Vec<String> = state
        .search_history(None)
        .expect("reads the history")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    ids.sort();
    ids
}

fn manual_work() -> (Arc<ManualTime>, RecurringWork) {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let work = RecurringWork::new(Arc::clone(&time) as Arc<dyn Timers>);
    (time, work)
}

#[test]
fn the_retention_cleanup_runs_soon_after_the_start_and_deletes_the_expired_entries() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = opened_state(dir.path());
    store_entry_from(&state, "old", 40);
    store_entry_from(&state, "fresh", 1);
    let (time, work) = manual_work();
    let _cleanup = schedule_retention(&work, Arc::clone(&state), Arc::new(AtomicU32::new(30)));

    time.advance(Duration::from_secs(10 * 60));

    assert_eq!(entry_ids(&state), ["fresh"]);
}

#[test]
fn the_retention_cleanup_reads_the_days_anew_on_every_run() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = opened_state(dir.path());
    store_entry_from(&state, "ten-days-old", 10);
    let days = Arc::new(AtomicU32::new(30));
    let (time, work) = manual_work();
    let _cleanup = schedule_retention(&work, Arc::clone(&state), Arc::clone(&days));
    time.advance(Duration::from_secs(10 * 60));
    assert_eq!(entry_ids(&state), ["ten-days-old"], "inside the period");

    days.store(5, Ordering::Relaxed);
    time.advance(RETENTION_CLEANUP_INTERVAL);

    assert!(entry_ids(&state).is_empty(), "outside the shortened period");
}

#[test]
fn stopping_the_watcher_ends_the_retention_cleanup() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = opened_state(dir.path());
    store_entry_from(&state, "old", 40);
    let (time, work) = manual_work();
    let running = Mutex::new(Some(Running {
        watch: WatchHandle::new(|| {}),
        retention: schedule_retention(&work, Arc::clone(&state), Arc::new(AtomicU32::new(30))),
    }));

    stop_watcher(&running);
    time.advance(RETENTION_CLEANUP_INTERVAL * 2);

    assert_eq!(entry_ids(&state), ["old"], "no run after the stop");
    assert_eq!(time.armed_live(), 0, "no armed fire is left");
}

#[test]
fn a_retention_change_deletes_the_entries_it_expires_at_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (gadget, _notified) = enabled(dir.path());
    let state = gadget.state().expect("enabled");
    store_entry_from(&state, "ten-days-old", 10);
    store_entry_from(&state, "fresh", 1);

    gadget.setting_changed("retention_days", serde_json::json!(5));

    assert_eq!(entry_ids(&state), ["fresh"]);
}

#[test]
fn a_retention_change_of_a_gadget_that_is_not_enabled_deletes_nothing_and_does_not_panic() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    gadget.setting_changed("retention_days", serde_json::json!(5));

    assert_eq!(gadget.retention_days.load(Ordering::Relaxed), 5);
}

#[test]
fn the_host_initializes_the_settings_with_the_published_defaults() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gadget = gadget_with_data_dir(dir.path());

    let initialized = gadget.initialize_settings(SettingsInit::empty());

    assert_eq!(
        initialized.entries(),
        default_settings(SettingsInit::empty()).entries()
    );
    assert!(
        !initialized.entries().is_empty(),
        "the gadget has defaults to publish"
    );
}
