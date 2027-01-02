// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::components::RowIcon;
use crate::ports::launcher::ResultSource;
use crate::test_support::hits;
use crate::test_support::ids::gid;
use std::cell::Cell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::entry_icon::DataUrl;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui_kit::Slot;

use gpui::{TestAppContext, VisualTestContext, WindowHandle};

use super::*;
use crate::components::ResultRow;
use crate::models::settings::SettingsModel;
use crate::shell::registry;
use crate::windows::launcher::bindings;
use crate::windows::launcher::window;

use crate::models::settings::SaveState;
use crate::ports::launcher::{Action, IconBytes, LauncherPort, SearchSink};
use crate::shell::spec::OpenRequest;
use crate::test_support::mascot_set::dir_store;
use crate::test_support::settings::{
    MakeSettings, run_held_writes, settings_model, settings_model_held,
};
use crate::windows::launcher::components::results_panel::results_accessible;
use crate::windows::launcher::lifecycle::LauncherServices;
use crate::windows::launcher::slots::ALL_SLOTS;
use torchsnap_ui::a11y::{Accessible, Role};

/// Answers every search at once with the entries whose title contains
/// the query, and records what `execute` was asked to run.
pub(in crate::windows::launcher) struct TestBackend {
    entries: Vec<SourcedEntry>,
    executed: Mutex<Vec<(String, Slot)>>,
    /// The numbers of the interactions that ran the actions.
    stamps: Mutex<Vec<u64>>,
}

impl LauncherPort for TestBackend {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        let entries = self
            .entries
            .iter()
            .filter(|entry| !query.is_empty() && entry.title.contains(&query))
            .cloned()
            .collect();
        sink(SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(entries),
        });
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, torchsnap_base::error::SharedError> {
        let item_id = entry.item.as_str();
        self.stamps
            .lock()
            .expect("no test thread panics while holding the lock")
            .push(stamp.value);
        self.executed
            .lock()
            .expect("no test thread panics while holding the lock")
            .push((item_id.to_owned(), slot));
        if item_id.starts_with("failing") {
            Err(torchsnap_base::error::SharedError::msg("boom"))
        } else if item_id.starts_with("view") {
            Ok(PostAction::OpenView(crate::ports::launcher::ViewAsk {
                view: "things".into(),
                argument: None,
                query: String::new(),
            }))
        } else if item_id.starts_with("dismissing") {
            Ok(PostAction::Dismiss)
        } else {
            Ok(PostAction::KeepOpen)
        }
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, torchsnap_base::error::SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    // A test port opens no view.
    fn open_view(
        &self,
        _: &torchsnap_gadget_manifest::GadgetId,
        _: crate::ports::launcher::OpenView,
        _: crate::ports::launcher::ViewSink,
    ) -> Result<Box<dyn crate::ports::launcher::ViewHandle>, crate::ports::launcher::OpenRefused>
    {
        Err(crate::ports::launcher::OpenRefused::Closed)
    }
}

/// An entry titled `title` (also its id) that fills `slots`. Scores
/// fall with the index, so the list keeps the given order.
pub(in crate::windows::launcher) fn entry(
    index: usize,
    title: &str,
    slots: &[Slot],
) -> SourcedEntry {
    SourcedEntry {
        source: gid("test"),
        id: title.into(),
        title: title.into(),
        subtitle: None,
        icon: None,
        score: 1000 - index as u32,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: slots.iter().map(|slot| Action::unlabeled(*slot)).collect(),
    }
}

fn entries(titles: &[(&str, &[Slot])]) -> Vec<SourcedEntry> {
    titles
        .iter()
        .enumerate()
        .map(|(index, (title, slots))| entry(index, title, slots))
        .collect()
}

/// A launcher in a test window, on a `LauncherSession` with `backend`.
pub(in crate::windows::launcher) fn launcher(
    backend: Arc<TestBackend>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    launcher_with_settings(
        backend,
        crate::test_support::settings::FakeSettings::new([]),
        cx,
    )
}

/// Like `launcher`, over a settings model on `store`.
fn launcher_with_settings(
    backend: Arc<TestBackend>,
    store: Arc<crate::test_support::settings::FakeSettings>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    launcher_on(gpui::OperatingSystem::Mac, backend, store, cx)
}

/// Like `launcher_with_settings`, with the keys of `os` bound.
fn launcher_on(
    os: gpui::OperatingSystem,
    backend: Arc<TestBackend>,
    store: Arc<crate::test_support::settings::FakeSettings>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::app::keymap::bind(os, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = crate::test_support::settings::settings_model(store, cx);
        let services = LauncherServices::without_gadgets(backend, launcher_session, settings, cx)
            .on_test_executor();
        cx.set_global(services);
    });
    cx.add_window_view(Launcher::new)
}

/// A settings model over an empty fake store: every key at its
/// default.
pub(in crate::windows::launcher) fn test_settings(cx: &mut App) -> Entity<SettingsModel> {
    use crate::test_support::settings::{FakeSettings, settings_model};
    settings_model(FakeSettings::new([]), cx)
}

pub(in crate::windows::launcher) fn backend(entries: Vec<SourcedEntry>) -> Arc<TestBackend> {
    Arc::new(TestBackend {
        entries,
        executed: Mutex::new(Vec::new()),
        stamps: Mutex::new(Vec::new()),
    })
}

pub(in crate::windows::launcher) fn type_query(
    launcher: &Entity<Launcher>,
    text: &str,
    cx: &mut VisualTestContext,
) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query(text, window, cx)
    });
    cx.run_until_parked();
}

pub(in crate::windows::launcher) fn executed(backend: &TestBackend) -> Vec<(String, Slot)> {
    std::mem::take(
        &mut *backend
            .executed
            .lock()
            .expect("no test thread panics while holding the lock"),
    )
}

fn selected(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> usize {
    launcher.read_with(cx, |launcher, _| launcher.list.selected())
}

/// The card's height in the last frame drawn.
fn drawn_card_height(cx: &mut VisualTestContext) -> f32 {
    cx.run_until_parked();
    let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
    f32::from(card.size.height)
}

fn assert_height(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-3,
        "height {actual}, expected {expected}"
    );
}

// ---- accessibility ----

#[gpui::test]
fn the_window_announces_its_title(cx: &mut TestAppContext) {
    let (_launcher, cx) = launcher(backend(Vec::new()), cx);
    assert_eq!(
        cx.window_title().as_deref(),
        Some(WindowId::Launcher.title())
    );
}

/// The result the query field names as its active option.
fn active_label(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, cx| {
        launcher
            .input
            .read(cx)
            .exposed_active_option()
            .map(|option| format!("{} ({}/{})", option.label, option.position, option.size))
    })
}

#[gpui::test]
fn the_query_field_names_the_selected_result_as_its_active_option(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("alpha", &[]), ("beta", &[])])), cx);
    assert_eq!(active_label(&launcher, cx), None, "nothing is listed yet");

    type_query(&launcher, "a", cx);
    assert_eq!(active_label(&launcher, cx).as_deref(), Some("alpha (1/2)"));
    cx.simulate_keystrokes("down");
    assert_eq!(active_label(&launcher, cx).as_deref(), Some("beta (2/2)"));
    cx.simulate_keystrokes("up");
    assert_eq!(active_label(&launcher, cx).as_deref(), Some("alpha (1/2)"));
}

#[gpui::test]
fn clearing_the_query_clears_the_active_option(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("alpha", &[])])), cx);
    type_query(&launcher, "a", cx);
    assert!(active_label(&launcher, cx).is_some());
    type_query(&launcher, "", cx);
    assert_eq!(active_label(&launcher, cx), None);
}

// ---- keys ----

#[gpui::test]
fn each_slot_key_runs_its_slot_when_filled(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("app", &ALL_SLOTS)]));
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "app", cx);

    let keys = [
        ("enter", Slot::Primary),
        ("cmd-enter", Slot::Secondary),
        ("cmd-c", Slot::Copy),
        ("cmd-shift-r", Slot::Reveal),
        ("cmd-backspace", Slot::Delete),
        ("cmd-,", Slot::OpenSettings),
    ];
    for (key, slot) in keys {
        cx.simulate_keystrokes(key);
        assert_eq!(executed(&backend), [("app".to_owned(), slot)], "{key}");
    }
}

/// A launcher with the Linux keys bound.
fn launcher_on_linux(
    backend: Arc<TestBackend>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    launcher_on(
        gpui::OperatingSystem::Linux,
        backend,
        crate::test_support::settings::FakeSettings::new([]),
        cx,
    )
}

#[gpui::test]
fn each_slot_key_holds_ctrl_on_linux(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("app", &ALL_SLOTS)]));
    let (launcher, cx) = launcher_on_linux(backend.clone(), cx);
    type_query(&launcher, "app", cx);

    let keys = [
        ("enter", Slot::Primary),
        ("ctrl-enter", Slot::Secondary),
        ("ctrl-c", Slot::Copy),
        ("ctrl-shift-r", Slot::Reveal),
        ("ctrl-backspace", Slot::Delete),
        ("ctrl-,", Slot::OpenSettings),
    ];
    for (key, slot) in keys {
        cx.simulate_keystrokes(key);
        assert_eq!(executed(&backend), [("app".to_owned(), slot)], "{key}");
    }
    // The macOS keys run nothing.
    cx.simulate_keystrokes("cmd-enter cmd-c cmd-shift-r cmd-,");
    assert!(executed(&backend).is_empty());
}

#[gpui::test]
fn ctrl_backspace_deletes_the_entry_on_linux_only_when_it_has_a_delete_slot(
    cx: &mut TestAppContext,
) {
    let backend = backend(entries(&[
        ("with delete", &[Slot::Delete]),
        ("without delete", &[]),
    ]));
    let (launcher, cx) = launcher_on_linux(backend.clone(), cx);

    type_query(&launcher, "with delete", cx);
    cx.simulate_keystrokes("ctrl-backspace");
    assert_eq!(
        executed(&backend),
        [("with delete".to_owned(), Slot::Delete)]
    );
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(launcher.query, "with delete");
    });

    // Without a delete slot the key deletes a word of the query.
    type_query(&launcher, "without delete", cx);
    cx.simulate_keystrokes("ctrl-backspace");
    assert!(executed(&backend).is_empty());
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, "without "));
}

#[gpui::test]
fn the_footer_on_linux_shows_the_linux_slot_keys(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("app", &[Slot::Primary, Slot::Copy])]));
    let (launcher, cx) = launcher_on_linux(backend, cx);
    type_query(&launcher, "app", cx);
    let footer = launcher.read_with(cx, |launcher, cx| {
        launcher.footer_state(torchsnap_ui::keys::key_system(cx))
    });
    let keys: Vec<Vec<String>> = footer
        .hints
        .iter()
        .map(|hint| hint.combo.caps(gpui::OperatingSystem::Linux))
        .collect();
    assert_eq!(keys, [["Ctrl", "C"]]);
}

/// `keystroke` going down, as the platform reports it: `is_held` for a
/// repeat of a key that stays down. Returns whether the key goes on to the
/// platform's text input.
fn key_down(cx: &mut VisualTestContext, keystroke: &str, is_held: bool) -> bool {
    let keystroke =
        torchsnap_ui::keys::parse_keystroke(keystroke).expect("the test names a valid key");
    let result = cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                keystroke,
                is_held,
                prefer_character_input: false,
            }),
            cx,
        )
    });
    cx.run_until_parked();
    result.propagate
}

fn key_up(cx: &mut VisualTestContext, keystroke: &str) {
    let keystroke =
        torchsnap_ui::keys::parse_keystroke(keystroke).expect("the test names a valid key");
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
}

#[gpui::test]
fn a_held_slot_key_runs_its_slot_once_per_press(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("app", &ALL_SLOTS)]));
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "app", cx);

    let keys = [
        ("enter", Slot::Primary),
        ("cmd-enter", Slot::Secondary),
        ("cmd-c", Slot::Copy),
        ("cmd-shift-r", Slot::Reveal),
        ("cmd-backspace", Slot::Delete),
        ("cmd-,", Slot::OpenSettings),
    ];
    for (key, slot) in keys {
        for press in 0..2 {
            key_down(cx, key, false);
            for _ in 0..3 {
                assert!(!key_down(cx, key, true), "a repeat of {key} went on");
            }
            key_up(cx, key);
            assert_eq!(
                executed(&backend),
                [("app".to_owned(), slot)],
                "{key}, press {press}"
            );
        }
    }
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, "app"));
}

/// Cmd+, is the app's key for Torchsnap's settings in every window, and
/// the open-settings slot's key in the launcher. With the app's handler of
/// `OpenSettings` installed, as the running app has it, the slot wins
/// while the selected entry fills it, once per press; else the key opens
/// Torchsnap's settings.
#[gpui::test]
fn cmd_comma_runs_the_open_settings_slot_and_else_opens_the_settings(cx: &mut TestAppContext) {
    let backend = backend(entries(&[
        ("app", &[Slot::Primary, Slot::OpenSettings]),
        ("plain", &[Slot::Primary]),
    ]));
    let (launcher, cx) = launcher(backend.clone(), cx);
    let opened: Rc<std::cell::RefCell<Vec<OpenRequest>>> = Rc::default();
    cx.update(|_, cx| {
        crate::app::actions::init(cx);
        let record = opened.clone();
        crate::shell::registry::register_opener(
            crate::shell::spec::WindowId::Settings,
            move |request, _| {
                record.borrow_mut().push(request);
                Ok(())
            },
            cx,
        );
    });

    type_query(&launcher, "app", cx);
    for press in 0..2 {
        key_down(cx, "cmd-,", false);
        assert!(!key_down(cx, "cmd-,", true), "a repeat of Cmd+, went on");
        key_up(cx, "cmd-,");
        assert_eq!(
            executed(&backend),
            [("app".to_owned(), Slot::OpenSettings)],
            "press {press}"
        );
    }
    assert!(opened.borrow().is_empty(), "the slot ran instead");

    type_query(&launcher, "plain", cx);
    cx.simulate_keystrokes("cmd-,");
    cx.run_until_parked();
    assert!(executed(&backend).is_empty());
    assert_eq!(*opened.borrow(), [OpenRequest::Settings { section: None }]);
}

/// The search field's keys repeat as before: a held letter, and a held
/// Backspace while the selected entry has no delete slot.
#[gpui::test]
fn a_held_key_of_the_field_still_repeats(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("app", &[Slot::Primary])]));
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "app", cx);

    assert!(
        key_down(cx, "a", true),
        "a held letter stopped short of the text input"
    );

    for _ in 0..2 {
        key_down(cx, "backspace", true);
    }
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, "a"));
    assert!(executed(&backend).is_empty());
}

/// A slot key clears the footer line before its action runs, as every
/// other key does.
#[gpui::test]
fn a_slot_key_clears_the_footer_line(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("app", &[Slot::Copy])]));
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "app", cx);
    launcher.update(cx, |launcher, _| {
        launcher.footer_line = Some(FooterLine::error("app failed: boom"));
    });

    cx.simulate_keystrokes("cmd-c");

    assert_eq!(executed(&backend), [("app".to_owned(), Slot::Copy)]);
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.footer_line, None));
}

#[gpui::test]
fn slot_keys_do_nothing_for_empty_slots(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("app", &[Slot::Primary])]));
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "app", cx);

    cx.simulate_keystrokes("cmd-enter cmd-c cmd-shift-r cmd-,");
    assert!(executed(&backend).is_empty());
    // Without a delete slot Cmd+Backspace edits the query instead.
    cx.simulate_keystrokes("cmd-backspace");
    assert!(executed(&backend).is_empty());
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, ""));
}

#[gpui::test]
fn the_query_field_edits_by_word_and_undoes(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
    type_query(&launcher, "foo bar", cx);

    cx.simulate_keystrokes("alt-backspace");
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, "foo "));
    cx.simulate_keystrokes("cmd-z");
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, "foo bar"));
}

#[gpui::test]
fn cmd_backspace_deletes_the_entry_only_when_it_has_a_delete_slot(cx: &mut TestAppContext) {
    let backend = backend(entries(&[
        ("with delete", &[Slot::Delete]),
        ("without delete", &[]),
    ]));
    let (launcher, cx) = launcher(backend.clone(), cx);

    type_query(&launcher, "with delete", cx);
    cx.simulate_keystrokes("cmd-backspace");
    assert_eq!(
        executed(&backend),
        [("with delete".to_owned(), Slot::Delete)]
    );
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(launcher.query, "with delete");
    });

    type_query(&launcher, "without delete", cx);
    cx.simulate_keystrokes("cmd-backspace");
    assert!(executed(&backend).is_empty());
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, ""));
}

/// The app binds every key once, in the keymap step.
fn bind_keys_as_the_app_starts(cx: &mut TestAppContext) {
    cx.update(|cx| crate::app::keymap::install(gpui::OperatingSystem::Mac, cx));
}

#[gpui::test]
fn cmd_backspace_runs_the_delete_slot_with_the_keys_bound_as_the_app_starts(
    cx: &mut TestAppContext,
) {
    bind_keys_as_the_app_starts(cx);
    let backend = backend(entries(&[("with delete", &[Slot::Delete])]));
    let (launcher, cx) = launcher(backend.clone(), cx);

    type_query(&launcher, "with delete", cx);
    cx.simulate_keystrokes("cmd-backspace");
    assert_eq!(
        executed(&backend),
        [("with delete".to_owned(), Slot::Delete)]
    );
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(launcher.query, "with delete");
    });
}

#[gpui::test]
fn cmd_backspace_clears_the_query_without_a_delete_slot_with_the_keys_bound_as_the_app_starts(
    cx: &mut TestAppContext,
) {
    bind_keys_as_the_app_starts(cx);
    let backend = backend(entries(&[("without delete", &[])]));
    let (launcher, cx) = launcher(backend.clone(), cx);

    type_query(&launcher, "without delete", cx);
    cx.simulate_keystrokes("cmd-backspace");
    assert!(executed(&backend).is_empty());
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.query, ""));
}

/// The text field's keys are one entry of the key table, shared by
/// every window with a field.
#[gpui::test]
fn the_launcher_binds_no_text_field_key_itself(cx: &mut TestAppContext) {
    let text_actions: Vec<&str> = cx
        .update(|cx| bindings(gpui::OperatingSystem::Mac, cx))
        .iter()
        .map(|binding| binding.action().name())
        .filter(|name| name.starts_with("text::"))
        .collect();
    assert!(text_actions.is_empty(), "{text_actions:?}");
}

/// An entry as the real catalog sends it: `source` is the gadget that
/// owns it.
fn catalog_entry(index: usize, source: &str, id: &str) -> SourcedEntry {
    SourcedEntry {
        source: gid(source),
        ..entry(index, id, &[Slot::Primary])
    }
}

#[gpui::test]
fn the_developer_tools_entry_is_hidden_while_the_dev_console_is_off(cx: &mut TestAppContext) {
    use crate::test_support::settings::FakeSettings;

    let entries = || {
        vec![
            catalog_entry(0, DEVELOPER_TOOLS_SOURCE, "settings"),
            catalog_entry(1, DEVELOPER_TOOLS_SOURCE, DEVELOPER_TOOLS_ID),
        ]
    };
    let titles = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .results
                .rows()
                .map(|entry| entry.id)
                .collect::<Vec<_>>()
        })
    };

    let off = backend(entries());
    let (launcher_off, cx) = launcher_with_settings(
        off,
        FakeSettings::new([("dev_console.enabled", serde_json::json!(false))]),
        cx,
    );
    type_query(&launcher_off, "s", cx);
    assert_eq!(titles(&launcher_off, cx), ["settings"]);
}

#[gpui::test]
fn the_developer_tools_entry_is_listed_while_the_dev_console_is_on(cx: &mut TestAppContext) {
    use crate::test_support::settings::FakeSettings;

    let entries = vec![
        catalog_entry(0, DEVELOPER_TOOLS_SOURCE, "settings"),
        catalog_entry(1, DEVELOPER_TOOLS_SOURCE, DEVELOPER_TOOLS_ID),
    ];
    let (launcher, cx) = launcher_with_settings(
        backend(entries),
        FakeSettings::new([("dev_console.enabled", serde_json::json!(true))]),
        cx,
    );
    type_query(&launcher, "s", cx);
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.results.len(), 2));
}

#[gpui::test]
fn a_gadget_entry_that_happens_to_be_named_devtools_is_kept(cx: &mut TestAppContext) {
    let entries = vec![catalog_entry(0, "some-gadget", DEVELOPER_TOOLS_ID)];
    let (launcher, cx) = launcher(backend(entries), cx);
    type_query(&launcher, "d", cx);
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.results.len(), 1));
}

#[test]
fn the_filtered_entry_belongs_to_the_bundled_commands_gadget() {
    let manifest = crate::test_support::repository_gadgets::manifest_of(DEVELOPER_TOOLS_SOURCE);
    assert_eq!(manifest.gadget.name, "Torchsnap Commands");
    let source = include_str!("../../../../../gadgets/app-torchsnap-builtin-commands/src/lib.rs");
    assert!(
        source.contains(&format!("ui::item(\"{DEVELOPER_TOOLS_ID}\"")),
        "the gadget declares the row"
    );
}

#[gpui::test]
fn arrow_and_page_keys_move_the_selection(cx: &mut TestAppContext) {
    let titles: Vec<String> = (0..20).map(|index| format!("app{index:02}")).collect();
    let list: Vec<(&str, &[Slot])> = titles
        .iter()
        .map(|title| (title.as_str(), &[][..]))
        .collect();
    let (launcher, cx) = launcher(backend(entries(&list)), cx);
    type_query(&launcher, "app", cx);

    cx.simulate_keystrokes("down down");
    assert_eq!(selected(&launcher, cx), 2);
    cx.simulate_keystrokes("up");
    assert_eq!(selected(&launcher, cx), 1);
    cx.simulate_keystrokes("pagedown");
    assert_eq!(selected(&launcher, cx), 9);
    cx.simulate_keystrokes("pageup pageup");
    assert_eq!(selected(&launcher, cx), 0);
}

#[gpui::test]
fn escape_clears_the_query_first(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
    type_query(&launcher, "app", cx);

    cx.simulate_keystrokes("escape");
    launcher.read_with(cx, |launcher, cx| {
        assert_eq!(launcher.query, "");
        assert_eq!(launcher.input.read(cx).text(), "");
        assert!(launcher.results.is_empty());
    });
}

#[test]
fn the_rows_sit_in_a_labelled_list_box() {
    assert_eq!(
        results_accessible(),
        Accessible::labelled(Role::ListBox, "Results")
    );
}

#[gpui::test]
fn tab_and_shift_tab_keep_the_focus_on_the_query_field(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
    type_query(&launcher, "app", cx);
    let on_the_query = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.update_in(cx, |launcher, window, cx| {
            launcher.input.focus_handle(cx).is_focused(window)
        })
    };
    assert!(on_the_query(&launcher, cx), "the field starts focused");

    cx.simulate_keystrokes("tab");
    assert!(on_the_query(&launcher, cx), "tab left the field");
    cx.simulate_keystrokes("shift-tab");
    assert!(on_the_query(&launcher, cx), "shift-tab left the field");
}

#[gpui::test]
fn the_query_field_shows_no_focus_ring_while_the_person_types(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("app", &[])])), cx);
    type_query(&launcher, "app", cx);
    cx.simulate_keystrokes("a");
    assert!(
        torchsnap_ui::test_support::ring::ring_quad(cx).is_none(),
        "the field always holds focus, so a ring would stay painted"
    );
}

#[gpui::test]
fn escape_on_an_empty_query_dismisses_the_launcher(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "alpha", &mut window);

    window.simulate_keystrokes("escape");
    assert!(
        cx.update(|cx| lifecycle::is_visible(cx)),
        "the first escape only clears the query"
    );
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn an_action_error_shows_until_the_next_key(cx: &mut TestAppContext) {
    let backend = backend(entries(&[
        ("failing", &[Slot::Primary]),
        ("other", &[Slot::Primary]),
    ]));
    let (launcher, cx) = launcher(backend, cx);
    type_query(&launcher, "i", cx);

    cx.simulate_keystrokes("enter");
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(
            launcher.footer_line,
            Some(FooterLine::error("failing failed: boom"))
        );
    });
    cx.simulate_keystrokes("down");
    launcher.read_with(cx, |launcher, _| assert_eq!(launcher.footer_line, None));
}

#[gpui::test]
fn a_lone_modifier_keeps_the_action_error(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("failing", &[Slot::Primary])]));
    let (launcher, cx) = launcher(backend, cx);
    type_query(&launcher, "i", cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    // Pressing and releasing Shift, Cmd, Alt or Ctrl alone.
    for modifiers in [
        gpui::Modifiers::shift(),
        gpui::Modifiers::command(),
        gpui::Modifiers::alt(),
        gpui::Modifiers::control(),
    ] {
        cx.simulate_modifiers_change(modifiers);
        cx.simulate_modifiers_change(gpui::Modifiers::none());
    }
    launcher.read_with(cx, |launcher, _| assert!(launcher.footer_line.is_some()));

    cx.simulate_keystrokes("down");
    launcher.read_with(cx, |launcher, _| assert!(launcher.footer_line.is_none()));
}

#[gpui::test]
fn an_entry_that_asks_for_a_view_opens_it_and_says_so_when_it_cannot(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("view of things", &[Slot::Primary])]));
    let (launcher, cx) = launcher(backend, cx);
    type_query(&launcher, "view", cx);

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(
            launcher.footer_text().as_deref(),
            Some("test: the view could not open")
        );
    });
}

/// The centre of result row `index`, a little right of the card's left
/// edge.
fn row_point(index: usize) -> gpui::Point<gpui::Pixels> {
    let top = CARD_TOP_OFFSET + SearchRow::HEIGHT + 1.0 + index as f32 * ResultRow::HEIGHT;
    gpui::point(px(SHADOW_PADDING + 100.), px(top + ResultRow::HEIGHT / 2.0))
}

#[gpui::test]
fn the_pointer_selects_the_row_it_arrives_on_and_no_key_is_undone(cx: &mut TestAppContext) {
    let titles = ["row a", "row b", "row c"];
    let list: Vec<(&str, &[Slot])> = titles.iter().map(|title| (*title, &[][..])).collect();
    let (launcher, cx) = launcher(backend(entries(&list)), cx);
    type_query(&launcher, "row", cx);
    let none = gpui::Modifiers::none();

    cx.simulate_mouse_move(row_point(2), None, none);
    assert_eq!(selected(&launcher, cx), 2);

    // The arrow key moves the selection off the row under the pointer;
    // a small move inside that row leaves it there.
    cx.simulate_keystrokes("up");
    assert_eq!(selected(&launcher, cx), 1);
    cx.simulate_mouse_move(row_point(2) + gpui::point(px(3.), px(2.)), None, none);
    assert_eq!(selected(&launcher, cx), 1);

    // Reaching another row selects it again.
    cx.simulate_mouse_move(row_point(0), None, none);
    assert_eq!(selected(&launcher, cx), 0);
}

#[gpui::test]
fn a_click_on_a_row_leaves_the_focus_in_the_query_field(cx: &mut TestAppContext) {
    let primary: &[Slot] = &[Slot::Primary];
    let backend = backend(entries(&[("row a", primary), ("row b", primary)]));
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "row", cx);

    cx.simulate_click(row_point(1), gpui::Modifiers::none());
    cx.run_until_parked();

    let executed = backend
        .executed
        .lock()
        .expect("no test thread panics while holding the lock")
        .clone();
    assert_eq!(executed, [("row b".to_owned(), Slot::Primary)]);
    let on_the_query = launcher.update_in(cx, |launcher, window, cx| {
        launcher.input.focus_handle(cx).is_focused(window)
    });
    assert!(on_the_query, "the click took the focus from the field");
}

// ---- card and window height ----

/// The card with the search row alone.
const SEARCH: f32 = 60.0;
/// Mascot headroom above the card, the shadow pad below it.
const HEADROOM_AND_PAD: f32 = CARD_TOP_OFFSET + 64.0;
/// The divider under the search row and one 56 px row.
const DIVIDER: f32 = 1.0;
const ROW: f32 = 56.0;
/// A footer of one line, which is also the room the window reserves for it.
const FOOTER: f32 = 41.0;

// ---- gadget notice ----

/// 8 points of padding, a 24 point button and 8 points of padding. The
/// line between the notice and the results below is the results' own
/// [`DIVIDER`].
const NOTICE: f32 = 8.0 + 24.0 + 8.0;

/// A launcher whose gadgets model starts with `failures`, over
/// gadgets named Clipboard and App Launcher.
fn launcher_with_failures<'a>(
    failures: &[(&'static str, &'static str)],
    cx: &'a mut TestAppContext,
) -> (
    Entity<Launcher>,
    Arc<crate::test_support::gadgets::FakeGadgets>,
    &'a mut VisualTestContext,
) {
    launcher_with_problems(failures, Vec::new(), cx)
}

/// Like `launcher_with_failures`, with gadgets the loader skipped.
fn launcher_with_problems<'a>(
    failures: &[(&'static str, &'static str)],
    load_failures: Vec<torchsnap_gadget_host::LoadFailure>,
    cx: &'a mut TestAppContext,
) -> (
    Entity<Launcher>,
    Arc<crate::test_support::gadgets::FakeGadgets>,
    &'a mut VisualTestContext,
) {
    launcher_with_recovery(None, failures, load_failures, cx)
}

/// Like `launcher_with_problems`, with a damaged `settings.json` that
/// was moved to `recovery` at start.
fn launcher_with_recovery<'a>(
    recovery: Option<PathBuf>,
    failures: &[(&'static str, &'static str)],
    load_failures: Vec<torchsnap_gadget_host::LoadFailure>,
    cx: &'a mut TestAppContext,
) -> (
    Entity<Launcher>,
    Arc<crate::test_support::gadgets::FakeGadgets>,
    &'a mut VisualTestContext,
) {
    launcher_with_store(
        crate::test_support::settings::FakeSettings::new([]),
        settings_model,
        recovery,
        failures,
        load_failures,
        cx,
    )
}

/// Like `launcher_with_recovery`, over the settings model that
/// `make_settings` builds on `store`.
fn launcher_with_store<'a>(
    store: Arc<crate::test_support::settings::FakeSettings>,
    make_settings: MakeSettings,
    recovery: Option<PathBuf>,
    failures: &[(&'static str, &'static str)],
    load_failures: Vec<torchsnap_gadget_host::LoadFailure>,
    cx: &'a mut TestAppContext,
) -> (
    Entity<Launcher>,
    Arc<crate::test_support::gadgets::FakeGadgets>,
    &'a mut VisualTestContext,
) {
    use crate::test_support::gadgets::{FakeGadgets, bundled, gadgets_model};
    let fake = FakeGadgets::new(vec![
        bundled("app-torchsnap-clipboard-manager", "Clipboard"),
        bundled("app-torchsnap-launcher", "App Launcher"),
    ]);
    fake.set_failures(failures.iter().copied());
    fake.set_load_failures(load_failures);
    let backend = backend(entries(&[("one", &[])]));
    let handle = fake.clone();
    cx.update(|cx| {
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        if let Some(moved_to) = recovery {
            launcher_session.update(cx, |session, cx| {
                session.set_settings_recovery(moved_to, cx);
            });
        }
        let settings = make_settings(store, cx);
        crate::models::reset_dismissal_on_save(&settings, &launcher_session, cx);
        let gadgets = gadgets_model(handle, settings.clone(), cx);
        crate::models::forget_solved_problems(&gadgets, &launcher_session, cx);
        cx.set_global(
            LauncherServices::new(backend, launcher_session, settings, gadgets).on_test_executor(),
        );
    });
    let (launcher, cx) = cx.add_window_view(Launcher::new);
    cx.run_until_parked();
    (launcher, fake, cx)
}

fn notice(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        let rows: Vec<String> = notice_bar::notice_rows(&launcher.notices)
            .into_iter()
            .filter_map(|row| match row {
                notice_bar::NoticeRow::One(notice_bar::Notice::Gadget(problem)) => {
                    Some(problem.line.clone())
                }
                notice_bar::NoticeRow::One(_) => None,
                notice_bar::NoticeRow::More(count) => Some(notice_bar::more_text(count)),
            })
            .collect();
        (!rows.is_empty()).then(|| rows.join(" / "))
    })
}

fn shown_recovery(launcher: &Launcher) -> Option<PathBuf> {
    launcher.notices.iter().find_map(|notice| match notice {
        notice_bar::Notice::Recovery(moved_to) => Some(moved_to.clone()),
        _ => None,
    })
}

#[gpui::test]
fn a_gadget_that_failed_to_start_is_named_in_a_notice_at_start(cx: &mut TestAppContext) {
    let (launcher, _, cx) =
        launcher_with_failures(&[("app-torchsnap-clipboard-manager", "broken")], cx);
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Clipboard failed to start")
    );
    assert!(
        cx.debug_bounds("gadget-notice-app-torchsnap-clipboard-manager")
            .is_some()
    );
    assert_height(drawn_card_height(cx), SEARCH + NOTICE);
}

#[gpui::test]
fn a_gadget_the_loader_skipped_is_named_with_its_reason(cx: &mut TestAppContext) {
    use crate::test_support::gadgets::load_failure;
    let (launcher, _, cx) = launcher_with_problems(
        &[],
        vec![load_failure("Weather", "manifest.toml is not valid")],
        cx,
    );
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Weather could not be loaded: manifest.toml is not valid")
    );
    assert_height(drawn_card_height(cx), SEARCH + NOTICE);
}

#[gpui::test]
fn every_skipped_gadget_has_a_notice_beside_those_that_failed_to_start(cx: &mut TestAppContext) {
    use crate::test_support::gadgets::load_failure;
    let (launcher, _, cx) = launcher_with_problems(
        &[],
        vec![load_failure("Weather", "a"), load_failure("Notes", "b")],
        cx,
    );
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Weather could not be loaded: a / Notes could not be loaded: b")
    );

    let (launcher, _, cx) = launcher_with_problems(
        &[("app-torchsnap-clipboard-manager", "broken")],
        vec![load_failure("Weather", "a")],
        cx,
    );
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Clipboard failed to start / Weather could not be loaded: a")
    );
}

/// Makes the launcher's gadgets model read the skipped gadgets again,
/// after a test changed what the fake reports.
fn reread_gadgets(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    launcher.update(cx, |launcher, cx| {
        let gadgets = launcher.gadgets.clone();
        gadgets.update(cx, |model, cx| model.reread_list(cx));
    });
}

#[gpui::test]
fn dismissing_hides_a_skipped_gadget_until_another_one_is_skipped(cx: &mut TestAppContext) {
    use crate::test_support::gadgets::load_failure;
    let (launcher, fake, cx) = launcher_with_problems(&[], vec![load_failure("Weather", "a")], cx);
    let dismiss = cx
        .debug_bounds("gadget-notice-load:/gadgets/Weather-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    assert_eq!(notice(&launcher, cx), None);

    fake.set_load_failures(vec![
        load_failure("Weather", "a"),
        load_failure("Notes", "b"),
    ]);
    reread_gadgets(&launcher, cx);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Notes could not be loaded: b")
    );
}

// ---- settings recovery notice ----

const MOVED: &str = "/data/settings.json.broken-20261117-101500";

fn recovered(cx: &mut TestAppContext) -> (Entity<Launcher>, &mut VisualTestContext) {
    let (launcher, _, cx) = launcher_with_recovery(Some(PathBuf::from(MOVED)), &[], Vec::new(), cx);
    (launcher, cx)
}

fn session_recovery(cx: &mut VisualTestContext) -> Option<PathBuf> {
    cx.update(|_, cx| {
        lifecycle::services(cx)
            .session
            .read(cx)
            .settings_recovery()
            .map(Path::to_owned)
    })
}

#[gpui::test]
fn a_recovered_settings_file_is_named_in_a_notice_with_the_file_one_click_away(
    cx: &mut TestAppContext,
) {
    let (launcher, cx) = recovered(cx);

    assert!(cx.debug_bounds("settings-notice").is_some());
    assert!(cx.debug_bounds("settings-notice-open").is_some());
    assert!(cx.debug_bounds("settings-notice-dismiss").is_some());
    assert_eq!(notice(&launcher, cx), None);
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(shown_recovery(launcher).as_deref(), Some(Path::new(MOVED)));
    });
    assert_height(drawn_card_height(cx), SEARCH + NOTICE);
}

#[gpui::test]
fn show_file_reveals_the_moved_file(cx: &mut TestAppContext) {
    let (_launcher, cx) = recovered(cx);
    let fake = torchsnap_platform::fake::Fake::new();
    cx.update(|_, cx| {
        cx.set_global(AppState::new(fake.platform()));
        crate::test_support::app::on_test_executor(cx);
    });

    let open = cx
        .debug_bounds("settings-notice-open")
        .expect("the button is drawn");
    cx.simulate_click(open.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(fake.calls(), [format!("Opener::reveal_path {MOVED}")]);
}

/// The recovery notice over a platform whose opener is `opener`, on
/// core's blocking pool.
fn show_file_with(
    opener: Arc<dyn torchsnap_platform::Opener>,
    cx: &mut TestAppContext,
) -> &mut VisualTestContext {
    let (_launcher, cx) = recovered(cx);
    let mut platform = torchsnap_platform::fake::Fake::new().platform();
    platform.opener = opener;
    cx.update(|_, cx| {
        cx.set_global(AppState::new(platform));
        crate::test_support::app::on_core(cx);
    });
    let open = cx
        .debug_bounds("settings-notice-open")
        .expect("the button is drawn");
    cx.simulate_click(open.center(), gpui::Modifiers::none());
    cx
}

#[gpui::test]
async fn show_file_hands_the_path_to_the_opener_off_the_test_thread(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let (probe, mut seen) = ProbeOpener::new(false);

    let cx = show_file_with(probe, cx);
    let thread = seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert_ne!(thread, std::thread::current().id());
}

#[gpui::test]
async fn a_panicking_opener_leaves_the_launcher_usable(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let (probe, mut seen) = ProbeOpener::new(true);

    let cx = show_file_with(probe, cx);
    seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert!(cx.debug_bounds("settings-notice").is_some());
}

// ---- save failure notice ----

/// A change of a setting that the store cannot save, with its drain
/// run.
fn change_a_setting(value: bool, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let settings = lifecycle::services(cx).settings.clone();
        settings.update(cx, |settings, cx| {
            settings.set_raw("frecency.enabled", serde_json::json!(value), cx);
        });
    });
    cx.executor()
        .advance_clock(crate::models::settings::QUIET_PERIOD);
    cx.run_until_parked();
}

fn failing_launcher<'a>(
    recovery: Option<PathBuf>,
    failures: &[(&'static str, &'static str)],
    cx: &'a mut TestAppContext,
) -> (
    Entity<Launcher>,
    Arc<crate::test_support::settings::FakeSettings>,
    &'a mut VisualTestContext,
) {
    failing_launcher_on(settings_model, recovery, failures, cx)
}

/// [`failing_launcher`] with the settings model `make_settings` builds.
fn failing_launcher_on<'a>(
    make_settings: MakeSettings,
    recovery: Option<PathBuf>,
    failures: &[(&'static str, &'static str)],
    cx: &'a mut TestAppContext,
) -> (
    Entity<Launcher>,
    Arc<crate::test_support::settings::FakeSettings>,
    &'a mut VisualTestContext,
) {
    let store = crate::test_support::settings::FakeSettings::new([]);
    let handle = store.clone();
    let (launcher, _, cx) =
        launcher_with_store(store, make_settings, recovery, failures, Vec::new(), cx);
    (launcher, handle, cx)
}

fn shown_save(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<SaveState> {
    launcher.read_with(cx, |launcher, _| save_of(launcher))
}

fn save_of(launcher: &Launcher) -> Option<SaveState> {
    launcher.notices.iter().find_map(|notice| match notice {
        notice_bar::Notice::SaveFailure(save) => Some(save.clone()),
        _ => None,
    })
}

/// Runs the settings writes the held model keeps and what follows.
fn run_writes(cx: &mut VisualTestContext) {
    run_held_writes();
    cx.run_until_parked();
}

fn click_save_retry(cx: &mut VisualTestContext) {
    let retry = cx
        .debug_bounds("save-failure-notice-open")
        .expect("the button is drawn");
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_retry_that_fails_again_shows_while_it_runs_and_alerts_again(cx: &mut TestAppContext) {
    let (launcher, store, cx) = failing_launcher_on(settings_model_held, None, &[], cx);
    store.fail_saves();
    change_a_setting(false, cx);
    run_writes(cx);
    let failed = shown_save(&launcher, cx).expect("the notice shows");
    assert!(!failed.retrying);

    click_save_retry(cx);
    let running = shown_save(&launcher, cx).expect("the notice stays");
    assert!(running.retrying, "the notice says that the Retry runs");
    assert!(cx.debug_bounds("save-failure-notice").is_some());
    // The Retry button is disabled while its attempt runs.
    click_save_retry(cx);
    run_writes(cx);

    let again = shown_save(&launcher, cx).expect("the notice shows");
    assert!(!again.retrying);
    assert_eq!(
        again.failure.map(|error| error.to_string()),
        failed.failure.as_ref().map(ToString::to_string)
    );
    assert_eq!(
        again.alerts,
        failed.alerts + 1,
        "the line is a new alert, which is announced"
    );
    assert_eq!(
        store.writes().len(),
        2,
        "the disabled Retry started nothing"
    );
}

fn shown_alerts(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> u64 {
    shown_save(launcher, cx).expect("the notice shows").alerts
}

#[gpui::test]
fn an_ordinary_change_that_fails_again_after_the_interval_alerts_again(cx: &mut TestAppContext) {
    let (launcher, store, cx) = failing_launcher(None, &[], cx);
    store.fail_saves();
    change_a_setting(false, cx);
    let failed = shown_alerts(&launcher, cx);

    cx.executor()
        .advance_clock(crate::models::settings::REALERT_DELAY);
    change_a_setting(true, cx);

    assert_eq!(
        shown_alerts(&launcher, cx),
        failed + 1,
        "the line is a new alert, which is announced"
    );
}

#[gpui::test]
fn changes_that_fail_again_within_the_interval_do_not_alert_again(cx: &mut TestAppContext) {
    let (launcher, store, cx) = failing_launcher(None, &[], cx);
    store.fail_saves();
    change_a_setting(false, cx);
    let failed = shown_alerts(&launcher, cx);

    for value in [true, false] {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(10));
        change_a_setting(value, cx);
        assert_eq!(shown_alerts(&launcher, cx), failed, "set to {value}");
    }
}

#[gpui::test]
fn settings_that_could_not_be_saved_are_named_in_a_notice(cx: &mut TestAppContext) {
    let (launcher, store, cx) = failing_launcher(None, &[], cx);
    assert!(cx.debug_bounds("save-failure-notice").is_none());
    store.fail_saves();

    change_a_setting(false, cx);

    assert!(cx.debug_bounds("save-failure-notice").is_some());
    assert!(cx.debug_bounds("save-failure-notice-open").is_some());
    assert!(cx.debug_bounds("save-failure-notice-dismiss").is_some());
    launcher.read_with(cx, |launcher, _| {
        let shown = save_of(launcher)
            .and_then(|save| save.failure)
            .expect("the failure shows");
        assert_eq!(shown.to_string(), "Could not save the settings: disk full");
    });
    assert_height(drawn_card_height(cx), SEARCH + NOTICE);
}

#[gpui::test]
fn the_save_failure_comes_above_the_notice_of_a_failed_gadget(cx: &mut TestAppContext) {
    let (_, store, cx) =
        failing_launcher(None, &[("app-torchsnap-clipboard-manager", "broken")], cx);
    store.fail_saves();

    change_a_setting(false, cx);

    let save = cx
        .debug_bounds("save-failure-notice")
        .expect("the save row");
    let gadget = cx
        .debug_bounds("gadget-notice-app-torchsnap-clipboard-manager")
        .expect("the gadget row");
    assert!(save.origin.y < gadget.origin.y);
    assert_height(drawn_card_height(cx), SEARCH + 2.0 * NOTICE);
}

#[gpui::test]
fn the_recovery_notice_comes_above_the_save_failure(cx: &mut TestAppContext) {
    let (_, store, cx) =
        failing_launcher(Some(PathBuf::from("/data/settings.json.broken")), &[], cx);
    store.fail_saves();

    change_a_setting(false, cx);

    let recovery = cx
        .debug_bounds("settings-notice")
        .expect("the recovery row");
    let save = cx
        .debug_bounds("save-failure-notice")
        .expect("the save row");
    assert!(recovery.origin.y < save.origin.y);
}

#[gpui::test]
fn the_notice_goes_when_a_save_succeeds(cx: &mut TestAppContext) {
    let (launcher, store, cx) = failing_launcher(None, &[], cx);
    store.fail_saves();
    change_a_setting(false, cx);
    store.heal_saves();

    change_a_setting(true, cx);

    assert!(cx.debug_bounds("save-failure-notice").is_none());
    launcher.read_with(cx, |launcher, _| assert_eq!(save_of(launcher), None));
    assert_height(drawn_card_height(cx), SEARCH);
}

#[gpui::test]
fn retry_saves_again_and_the_notice_goes(cx: &mut TestAppContext) {
    let (_, store, cx) = failing_launcher(None, &[], cx);
    store.fail_saves();
    change_a_setting(false, cx);
    store.heal_saves();

    let retry = cx
        .debug_bounds("save-failure-notice-open")
        .expect("the button is drawn");
    cx.simulate_click(retry.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("save-failure-notice").is_none());
}

#[gpui::test]
fn a_dismissed_save_failure_stays_gone_in_a_new_window_and_after_another_failure(
    cx: &mut TestAppContext,
) {
    let (launcher, store, cx) = failing_launcher(None, &[], cx);
    store.fail_saves();
    change_a_setting(false, cx);
    let dismiss = cx
        .debug_bounds("save-failure-notice-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("save-failure-notice").is_none());
    assert_height(drawn_card_height(cx), SEARCH);
    drop(launcher);

    // The window is built again on every show, and a second failed
    // save does not bring the notice back.
    let (again, _) = cx.add_window_view(Launcher::new);
    cx.run_until_parked();
    change_a_setting(true, cx);
    again.read_with(cx, |launcher, _| assert_eq!(save_of(launcher), None));
}

#[gpui::test]
fn a_failure_after_a_successful_save_shows_again_although_the_last_was_dismissed(
    cx: &mut TestAppContext,
) {
    let (_, store, cx) = failing_launcher(None, &[], cx);
    store.fail_saves();
    change_a_setting(false, cx);
    let dismiss = cx
        .debug_bounds("save-failure-notice-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("save-failure-notice").is_none());

    store.heal_saves();
    change_a_setting(true, cx);
    store.fail_saves();
    change_a_setting(false, cx);

    assert!(cx.debug_bounds("save-failure-notice").is_some());
}

#[gpui::test]
fn dismissing_the_recovery_notice_removes_it_for_good(cx: &mut TestAppContext) {
    let (launcher, cx) = recovered(cx);
    let dismiss = cx
        .debug_bounds("settings-notice-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("settings-notice").is_none());
    assert_eq!(session_recovery(cx), None);
    assert_height(drawn_card_height(cx), SEARCH);
    drop(launcher);

    // The window is built again on every show; the notice stays gone.
    let (again, _) = cx.add_window_view(Launcher::new);
    cx.run_until_parked();
    again.read_with(cx, |launcher, _| assert_eq!(shown_recovery(launcher), None));
}

#[gpui::test]
fn the_recovery_notice_comes_back_with_each_window_until_it_is_dismissed(cx: &mut TestAppContext) {
    let (launcher, cx) = recovered(cx);
    drop(launcher);

    let (again, _) = cx.add_window_view(Launcher::new);
    cx.run_until_parked();

    again.read_with(cx, |launcher, _| {
        assert_eq!(shown_recovery(launcher).as_deref(), Some(Path::new(MOVED)));
    });
}

#[gpui::test]
fn the_recovery_notice_and_a_gadget_notice_show_together_and_go_alone(cx: &mut TestAppContext) {
    let (launcher, _, cx) = launcher_with_recovery(
        Some(PathBuf::from(MOVED)),
        &[("app-torchsnap-clipboard-manager", "broken")],
        Vec::new(),
        cx,
    );

    assert!(cx.debug_bounds("settings-notice").is_some());
    assert!(
        cx.debug_bounds("gadget-notice-app-torchsnap-clipboard-manager")
            .is_some()
    );
    assert_height(drawn_card_height(cx), SEARCH + 2.0 * NOTICE);

    let dismiss = cx
        .debug_bounds("settings-notice-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("settings-notice").is_none());
    assert!(
        cx.debug_bounds("gadget-notice-app-torchsnap-clipboard-manager")
            .is_some()
    );
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Clipboard failed to start")
    );
    assert_height(drawn_card_height(cx), SEARCH + NOTICE);
}

#[gpui::test]
fn a_dismissed_gadget_notice_stays_dismissed_when_the_window_is_built_again(
    cx: &mut TestAppContext,
) {
    use crate::test_support::gadgets::load_failure;
    let (launcher, _, cx) = launcher_with_problems(&[], vec![load_failure("Weather", "a")], cx);
    let dismiss = cx
        .debug_bounds("gadget-notice-load:/gadgets/Weather-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(notice(&launcher, cx), None);
    drop(launcher);

    // Hiding removes the window and showing builds a new one.
    let (again, _) = cx.add_window_view(Launcher::new);
    cx.run_until_parked();

    assert_eq!(notice(&again, cx), None);
}

#[gpui::test]
fn several_failed_gadgets_have_a_notice_each(cx: &mut TestAppContext) {
    let (launcher, _, cx) = launcher_with_failures(
        &[
            ("app-torchsnap-clipboard-manager", "a"),
            ("app-torchsnap-launcher", "b"),
        ],
        cx,
    );
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Clipboard failed to start / App Launcher failed to start")
    );
}

#[gpui::test]
fn a_crashed_gadget_that_is_always_on_gets_the_same_notice(cx: &mut TestAppContext) {
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    let commands = crate::ports::gadgets::GadgetDescription {
        always_on: true,
        ..crate::test_support::gadgets::bundled("commands", "Torchsnap Commands")
    };
    fake.set_gadgets(vec![commands]);
    cx.update(|_, cx| {
        let gadgets = lifecycle::services(cx).gadgets.clone();
        gadgets.update(cx, |model, cx| model.reread_list(cx));
    });
    fake.set_crashes([("commands", "wasm trap")]);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Torchsnap Commands crashed")
    );
}

#[gpui::test]
fn a_crashed_gadget_is_named_in_a_notice_until_it_is_turned_on_again(cx: &mut TestAppContext) {
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    fake.set_crashes([("app-torchsnap-launcher", "wasm trap")]);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("App Launcher crashed")
    );
    assert_height(drawn_card_height(cx), SEARCH + NOTICE);

    fake.set_crashes([]);
    cx.run_until_parked();
    assert_eq!(notice(&launcher, cx), None);
}

#[gpui::test]
fn a_gadget_that_cannot_watch_the_clipboard_is_named_until_the_note_goes(cx: &mut TestAppContext) {
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    fake.set_unwatched(["app-torchsnap-clipboard-manager"]);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Clipboard cannot watch the clipboard")
    );

    fake.set_unwatched([]);
    cx.run_until_parked();
    assert_eq!(notice(&launcher, cx), None);
}

#[gpui::test]
fn a_dismissed_clipboard_watch_notice_shows_again_when_the_note_comes_back(
    cx: &mut TestAppContext,
) {
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    fake.set_unwatched(["app-torchsnap-launcher"]);
    cx.run_until_parked();
    let dismiss = cx
        .debug_bounds("gadget-notice-clipboard-watch:app-torchsnap-launcher-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    assert_eq!(notice(&launcher, cx), None);

    // The next status change leaves the dismissed notice away.
    fake.announce();
    cx.run_until_parked();
    assert_eq!(notice(&launcher, cx), None);

    fake.set_unwatched([]);
    cx.run_until_parked();
    fake.set_unwatched(["app-torchsnap-launcher"]);
    cx.run_until_parked();

    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("App Launcher cannot watch the clipboard")
    );
}

/// The other notes are on the gadget's card only.
#[gpui::test]
fn the_other_host_notes_give_no_notice(cx: &mut TestAppContext) {
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    fake.set_host_notes([(
        "app-torchsnap-launcher",
        vec!["pictures are off", "a worker runs on", "a call ran long"],
    )]);
    cx.run_until_parked();
    assert_eq!(notice(&launcher, cx), None);
}

#[gpui::test]
fn crashed_gadgets_come_before_the_other_problems(cx: &mut TestAppContext) {
    use crate::test_support::gadgets::load_failure;
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    fake.set_crashes([
        ("app-torchsnap-launcher", "a"),
        ("app-torchsnap-clipboard-manager", "b"),
    ]);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Clipboard crashed / App Launcher crashed")
    );

    fake.set_crashes([("app-torchsnap-launcher", "a")]);
    fake.set_failures([("app-torchsnap-clipboard-manager", "broken")]);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("App Launcher crashed / Clipboard failed to start")
    );

    fake.set_failures([]);
    fake.set_load_failures(vec![load_failure("Weather", "a")]);
    reread_gadgets(&launcher, cx);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("App Launcher crashed / Weather could not be loaded: a")
    );
}

#[gpui::test]
fn a_dismissed_crash_notice_shows_again_when_the_gadget_crashes_anew(cx: &mut TestAppContext) {
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    fake.set_crashes([("app-torchsnap-launcher", "wasm trap")]);
    cx.run_until_parked();
    let dismiss = cx
        .debug_bounds("gadget-notice-crash:app-torchsnap-launcher-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    assert_eq!(notice(&launcher, cx), None);

    // Turned on again, then crashed again.
    fake.set_crashes([]);
    cx.run_until_parked();
    fake.set_crashes([("app-torchsnap-launcher", "wasm trap")]);
    cx.run_until_parked();

    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("App Launcher crashed")
    );
}

#[gpui::test]
fn dismissing_a_start_failure_does_not_hide_a_crash_of_the_same_gadget(cx: &mut TestAppContext) {
    let (launcher, fake, cx) = launcher_with_failures(&[("app-torchsnap-launcher", "broken")], cx);
    let dismiss = cx
        .debug_bounds("gadget-notice-app-torchsnap-launcher-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    assert_eq!(notice(&launcher, cx), None);

    fake.set_crashes([("app-torchsnap-launcher", "wasm trap")]);
    cx.run_until_parked();

    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("App Launcher crashed")
    );
}

#[gpui::test]
fn each_crashed_gadget_has_a_row_of_its_own_that_is_dismissed_alone(cx: &mut TestAppContext) {
    let (_, fake, cx) = launcher_with_failures(&[], cx);
    fake.set_crashes([
        ("app-torchsnap-launcher", "a"),
        ("app-torchsnap-clipboard-manager", "b"),
    ]);
    cx.run_until_parked();
    assert_height(drawn_card_height(cx), SEARCH + 2.0 * NOTICE);

    let dismiss = cx
        .debug_bounds("gadget-notice-crash:app-torchsnap-launcher-dismiss")
        .expect("the row of the launcher gadget has its button");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("gadget-notice-crash:app-torchsnap-launcher")
            .is_none()
    );
    assert!(
        cx.debug_bounds("gadget-notice-crash:app-torchsnap-clipboard-manager")
            .is_some()
    );
    assert_height(drawn_card_height(cx), SEARCH + NOTICE);
}

#[gpui::test]
fn from_four_notices_on_the_third_row_counts_the_rest_and_only_leads_to_the_settings(
    cx: &mut TestAppContext,
) {
    use crate::test_support::gadgets::load_failure;
    let (launcher, _, cx) = launcher_with_problems(
        &[],
        vec![
            load_failure("Weather", "a"),
            load_failure("Notes", "b"),
            load_failure("Tides", "c"),
            load_failure("Stars", "d"),
        ],
        cx,
    );

    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("Weather could not be loaded: a / Notes could not be loaded: b / and 2 more")
    );
    assert!(cx.debug_bounds("notice-more-open").is_some());
    assert!(cx.debug_bounds("notice-more-dismiss").is_none());
    assert_height(drawn_card_height(cx), SEARCH + 3.0 * NOTICE);
}

#[gpui::test]
fn without_failures_there_is_no_notice(cx: &mut TestAppContext) {
    let (launcher, _, cx) = launcher_with_failures(&[], cx);
    assert_eq!(notice(&launcher, cx), None);
    assert_height(drawn_card_height(cx), SEARCH);
}

#[gpui::test]
fn a_failure_after_start_shows_and_its_fix_hides_the_notice(cx: &mut TestAppContext) {
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    fake.set_failures([("app-torchsnap-launcher", "broken")]);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("App Launcher failed to start")
    );
    fake.set_failures([]);
    cx.run_until_parked();
    assert_eq!(notice(&launcher, cx), None);
}

#[gpui::test]
fn the_notice_sits_above_the_results(cx: &mut TestAppContext) {
    let (launcher, _, cx) =
        launcher_with_failures(&[("app-torchsnap-clipboard-manager", "broken")], cx);
    type_query(&launcher, "one", cx);
    assert_height(drawn_card_height(cx), SEARCH + NOTICE + DIVIDER + ROW);
}

#[gpui::test]
fn dismissing_hides_the_notice_until_another_gadget_fails(cx: &mut TestAppContext) {
    let (launcher, fake, cx) =
        launcher_with_failures(&[("app-torchsnap-clipboard-manager", "broken")], cx);
    let dismiss = cx
        .debug_bounds("gadget-notice-app-torchsnap-clipboard-manager-dismiss")
        .expect("the button is drawn");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    assert_eq!(notice(&launcher, cx), None);
    assert_height(drawn_card_height(cx), SEARCH);

    // The same failure announced again stays dismissed.
    fake.set_failures([("app-torchsnap-clipboard-manager", "still broken")]);
    cx.run_until_parked();
    assert_eq!(notice(&launcher, cx), None);

    fake.set_failures([
        ("app-torchsnap-clipboard-manager", "broken"),
        ("app-torchsnap-launcher", "b"),
    ]);
    cx.run_until_parked();
    assert_eq!(
        notice(&launcher, cx).as_deref(),
        Some("App Launcher failed to start")
    );
}

#[gpui::test]
fn the_button_opens_the_gadgets_settings_page(cx: &mut TestAppContext) {
    let opened = Rc::new(std::cell::RefCell::new(Vec::new()));
    let record = opened.clone();
    cx.update(|cx| {
        registry::register_opener(
            crate::shell::spec::WindowId::Settings,
            move |request, _| {
                record.borrow_mut().push(request);
                Ok(())
            },
            cx,
        );
    });
    let (_launcher, _, cx) =
        launcher_with_failures(&[("app-torchsnap-clipboard-manager", "broken")], cx);
    let open = cx
        .debug_bounds("gadget-notice-app-torchsnap-clipboard-manager-open")
        .expect("the button is drawn");
    cx.simulate_click(open.center(), gpui::Modifiers::none());
    assert_eq!(
        *opened.borrow(),
        [OpenRequest::Settings {
            section: Some("gadgets".to_owned())
        }]
    );
}

/// Answers like `TestBackend`, in two batches as two gadgets do: the
/// entries at even indices from one source, the rest from another.
struct TwoGadgetBackend(Vec<SourcedEntry>);

impl LauncherPort for TwoGadgetBackend {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        for (source, parity) in [("first", 0), ("second", 1)] {
            let entries = self
                .0
                .iter()
                .enumerate()
                .filter(|(index, entry)| {
                    index % 2 == parity && !query.is_empty() && entry.title.contains(&query)
                })
                .map(|(_, entry)| entry.clone())
                .collect();
            sink(SearchMessage::Results {
                source: ResultSource::Gadget { id: gid(source) },
                entries: hits::answered(entries),
            });
        }
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &EntryRef,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, torchsnap_base::error::SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, torchsnap_base::error::SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    // A test port opens no view.
    fn open_view(
        &self,
        _: &torchsnap_gadget_manifest::GadgetId,
        _: crate::ports::launcher::OpenView,
        _: crate::ports::launcher::ViewSink,
    ) -> Result<Box<dyn crate::ports::launcher::ViewHandle>, crate::ports::launcher::OpenRefused>
    {
        Err(crate::ports::launcher::OpenRefused::Closed)
    }
}

/// Typing "orbstack" in the real app changes the row count with
/// almost every letter, and with two gadgets answering, twice within
/// one key. A window that resizes on each change jumps on macOS, as
/// AppKit keeps a resized window's bottom edge, so the window keeps
/// one size while the query changes.
#[gpui::test]
fn typing_never_resizes_the_window(cx: &mut TestAppContext) {
    let titles = [
        "orbstack", "orbit", "orbital", "order", "organ", "origin", "ore", "orange", "oak", "oslo",
        "opal", "olive",
    ];
    let entries: Vec<SourcedEntry> = titles
        .iter()
        .enumerate()
        .map(|(index, title)| entry(index, title, &[Slot::Primary]))
        .collect();
    let (launcher, cx) = cx.add_window_view(|window, cx| {
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = test_settings(cx);
        let services = LauncherServices::without_gadgets(
            Arc::new(TwoGadgetBackend(entries)),
            launcher_session,
            settings,
            cx,
        )
        .on_test_executor();
        cx.set_global(services);
        Launcher::new(window, cx)
    });
    cx.run_until_parked();

    // Registered after the launcher's own observer, so it sees the
    // window as that observer left it after each notify.
    let sizes = Rc::new(std::cell::RefCell::new(Vec::new()));
    let record = sizes.clone();
    let _recording = cx.update(|window, cx| {
        let handle = window.window_handle();
        cx.observe(&launcher, move |_, cx| {
            let size = handle
                .update(cx, |_, window, _| window.bounds().size)
                .expect("the window is open");
            record.borrow_mut().push(size);
        })
    });
    let start = cx.update(|window, _| window.bounds().size);

    let mut current = start;
    let mut changes_per_key = Vec::new();
    for length in 1..="orbstack".len() {
        sizes.borrow_mut().clear();
        type_query(&launcher, &"orbstack"[..length], cx);
        let changes = sizes
            .borrow()
            .iter()
            .filter(|size| std::mem::replace(&mut current, **size) != **size)
            .count();
        changes_per_key.push(changes);
    }
    let end = cx.update(|window, _| window.bounds().size);
    assert_eq!(
        (end, changes_per_key.iter().sum::<usize>()),
        (start, 0),
        "size changes per key: {changes_per_key:?}"
    );
}

/// The card with a full page of eight rows and room for a one-line
/// footer, 538 points, which makes a window of 783.9 points.
const FULL_CARD: f32 = SEARCH + DIVIDER + 8.0 * ROW + FOOTER;

fn window_height_of(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    launcher.read_with(cx, |launcher, _| launcher.window_height())
}

#[gpui::test]
fn the_card_follows_the_results_inside_a_window_of_one_height(cx: &mut TestAppContext) {
    let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
    let mut list: Vec<(&str, &[Slot])> = vec![
        ("bare one", &[]),
        ("bare two", &[]),
        ("bare three", &[Slot::Copy]),
    ];
    list.extend(titles.iter().map(|title| (title.as_str(), &[][..])));
    let (launcher, cx) = launcher(backend(entries(&list)), cx);
    cx.run_until_parked();
    let window = HEADROOM_AND_PAD + FULL_CARD;
    assert_height(drawn_card_height(cx), SEARCH);
    assert_height(window_height_of(&launcher, cx), window);

    // Three rows; the selected first entry has no actions, no footer.
    type_query(&launcher, "bare", cx);
    assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 3.0 * ROW);
    assert_height(window_height_of(&launcher, cx), window);

    // Selecting the entry with a copy slot adds the footer.
    cx.simulate_keystrokes("down down");
    assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 3.0 * ROW + FOOTER);
    assert_height(window_height_of(&launcher, cx), window);

    // Twelve matches show eight rows.
    type_query(&launcher, "many", cx);
    assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 8.0 * ROW);
    assert_height(window_height_of(&launcher, cx), window);

    type_query(&launcher, "", cx);
    assert_height(drawn_card_height(cx), SEARCH);
    assert_height(window_height_of(&launcher, cx), window);
}

#[gpui::test]
fn the_card_draws_at_the_top_of_the_window_whatever_its_height(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(
        backend(entries(&[("app one", &[Slot::Copy]), ("app two", &[])])),
        cx,
    );
    for (query, height) in [
        ("", SEARCH),
        ("app", SEARCH + DIVIDER + 2.0 * ROW + FOOTER),
        ("app two", SEARCH + DIVIDER + ROW),
    ] {
        type_query(&launcher, query, cx);
        assert_height(drawn_card_height(cx), height);
        let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
        // Layout rounds the 197.9 point offset to a whole pixel.
        assert_eq!(f32::from(card.origin.y), CARD_TOP_OFFSET.round());
    }
}

/// A footer holds one line whatever its hints, so the card with it stays
/// inside the window the launcher keeps for a whole show, and the footer
/// takes no room from the rows of a short work area.
#[gpui::test]
fn a_footer_with_many_hints_stays_inside_the_window(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("app one", &[])])), cx);
    let tallest_card = SEARCH + DIVIDER + 8.0 * ROW + LauncherFooter::HEIGHT;
    assert_height(
        window_height_of(&launcher, cx),
        HEADROOM_AND_PAD + tallest_card,
    );

    // 596 points leave room for 5 rows beside a footer of one line.
    let frame = place_on(&launcher, 596.0, cx);
    let rows = SEARCH + DIVIDER + 5.0 * ROW + LauncherFooter::HEIGHT;
    assert_height(frame.height as f32, HEADROOM_AND_PAD + rows);
}

#[gpui::test]
fn the_placed_frame_does_not_follow_the_content(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(
        backend(entries(&[("app one", &[Slot::Copy]), ("app two", &[])])),
        cx,
    );
    let empty = place_on(&launcher, 1080.0, cx);
    assert_height(empty.height as f32, HEADROOM_AND_PAD + FULL_CARD);

    type_query(&launcher, "app", cx);
    assert_eq!(place_on(&launcher, 1080.0, cx), empty);
    cx.simulate_keystrokes("down");
    assert_eq!(place_on(&launcher, 1080.0, cx), empty);
}

#[gpui::test]
fn a_notice_after_placement_takes_its_room_from_the_rows(cx: &mut TestAppContext) {
    let (launcher, fake, cx) = launcher_with_failures(&[], cx);
    // 620 points leave room for five rows, as below.
    let frame = place_on(&launcher, 620.0, cx);
    let frame_card = SEARCH + DIVIDER + 5.0 * ROW + FOOTER;
    assert_height(frame.height as f32, HEADROOM_AND_PAD + frame_card);

    let full_page = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            (launcher.full_page_card_height(), launcher.window_height())
        })
    };
    fake.set_failures([("app-torchsnap-launcher", "broken")]);
    cx.run_until_parked();
    assert!(notice(&launcher, cx).is_some());
    let (card, window) = full_page(&launcher, cx);
    assert_height(card, SEARCH + NOTICE + DIVIDER + 4.0 * ROW + FOOTER);
    assert!(
        card <= frame_card,
        "{card} exceeds the frame's {frame_card}"
    );
    assert_height(window, HEADROOM_AND_PAD + frame_card);

    fake.set_failures([]);
    cx.run_until_parked();
    let (card, window) = full_page(&launcher, cx);
    assert_height(card, frame_card);
    assert_height(window, HEADROOM_AND_PAD + frame_card);
}

/// Places the launcher on a work area `work_height` high, as the
/// registry does before it shows the panel, and returns the frame.
fn place_on(
    launcher: &Entity<Launcher>,
    work_height: f64,
    cx: &mut VisualTestContext,
) -> torchsnap_platform::Rect {
    use crate::shell::spec::WindowSpec;
    let area = torchsnap_platform::Rect::new(0.0, 0.0, 1440.0, work_height);
    launcher.update(cx, |launcher, _| launcher.place(area).expect("a frame"))
}

fn visible_rows(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Range<usize> {
    launcher.read_with(cx, |launcher, _| {
        launcher.list.visible(launcher.results.len())
    })
}

#[gpui::test]
fn a_small_work_area_caps_the_rows_and_the_rest_scrolls(cx: &mut TestAppContext) {
    let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
    let list: Vec<(&str, &[Slot])> = titles
        .iter()
        .map(|title| (title.as_str(), &[][..]))
        .collect();
    let (launcher, cx) = launcher(backend(entries(&list)), cx);

    // 620 points: 197.9 headroom and 16 margin leave room for 5 rows
    // next to the search row, the divider and a reserved footer.
    let frame = place_on(&launcher, 620.0, cx);
    type_query(&launcher, "many", cx);
    assert_eq!(visible_rows(&launcher, cx), 0..5);
    assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 5.0 * ROW);
    // The card, even with its footer, ends above the work area's
    // bottom margin.
    let full_card = SEARCH + DIVIDER + 5.0 * ROW + FOOTER;
    assert_height(frame.height as f32, HEADROOM_AND_PAD + full_card);
    let card_bottom_above_area_bottom = frame.top() - f64::from(CARD_TOP_OFFSET + full_card);
    assert!(card_bottom_above_area_bottom >= placement::BOTTOM_MARGIN - 1e-6);

    // The rest is reachable: arrows scroll, page keys move by 5.
    cx.simulate_keystrokes("down down down down down");
    assert_eq!(selected(&launcher, cx), 5);
    assert_eq!(visible_rows(&launcher, cx), 1..6);
    cx.simulate_keystrokes("pagedown");
    assert_eq!(selected(&launcher, cx), 10);
    cx.simulate_keystrokes("pagedown");
    assert_eq!(selected(&launcher, cx), 11);
    assert_eq!(visible_rows(&launcher, cx), 7..12);
    assert_height(drawn_card_height(cx), SEARCH + DIVIDER + 5.0 * ROW);
}

#[gpui::test]
fn a_roomy_work_area_keeps_eight_rows(cx: &mut TestAppContext) {
    let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
    let list: Vec<(&str, &[Slot])> = titles
        .iter()
        .map(|title| (title.as_str(), &[][..]))
        .collect();
    let (launcher, cx) = launcher(backend(entries(&list)), cx);
    place_on(&launcher, 1080.0, cx);
    type_query(&launcher, "many", cx);
    assert_eq!(visible_rows(&launcher, cx), 0..8);
}

#[gpui::test]
fn a_work_area_below_one_row_still_shows_one(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("one", &[]), ("two", &[])])), cx);
    place_on(&launcher, 200.0, cx);
    type_query(&launcher, "o", cx);
    assert_eq!(visible_rows(&launcher, cx), 0..1);
}

#[gpui::test]
fn a_shrinking_work_area_keeps_the_selection_in_view(cx: &mut TestAppContext) {
    let titles: Vec<String> = (0..12).map(|index| format!("many{index:02}")).collect();
    let list: Vec<(&str, &[Slot])> = titles
        .iter()
        .map(|title| (title.as_str(), &[][..]))
        .collect();
    let (launcher, cx) = launcher(backend(entries(&list)), cx);
    type_query(&launcher, "many", cx);
    cx.simulate_keystrokes("down down down down down down down");
    assert_eq!(visible_rows(&launcher, cx), 0..8);
    place_on(&launcher, 620.0, cx);
    launcher.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx), 7);
    assert_eq!(visible_rows(&launcher, cx), 3..8);
}

#[gpui::test]
fn the_content_observer_does_not_notify_again(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("app", &[Slot::Copy])])), cx);
    let notifications = Rc::new(Cell::new(0));
    let _counting = cx.update(|_, cx| {
        let notifications = notifications.clone();
        cx.observe(&launcher, move |_, _| {
            notifications.set(notifications.get() + 1)
        })
    });

    // One notify that changes the height (rows and footer appear).
    launcher.update(cx, |launcher, cx| {
        launcher.query = "app".into();
        launcher.results.apply_batch(
            ResultSource::Gadget { id: gid("test") },
            hits::answered(entries(&[("app", &[Slot::Copy])])),
            |_, _| true,
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(notifications.get(), 1);
    assert_height(drawn_card_height(cx), SEARCH + DIVIDER + ROW + FOOTER);
}

// ---- mascot info overlay ----

/// The longest alt text of the mascot set, 144 characters.
pub(in crate::windows::launcher) const LONG_ALT: &str = "Snappy in the yellow tracksuit -- those of you lucky \
        enough to still have your apps, launch them. The mouse clicks you've lost belong to it now.";

fn show_mascot_info(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    launcher.update(cx, |launcher, cx| {
        launcher
            .mascot_info
            .update(cx, |overlay, cx| overlay.show(LONG_ALT, cx))
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_mascot_info_covers_the_card_and_wraps_a_long_text(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(entries(&[("app", &[Slot::Copy])])), cx);
    // 14 px text on 20 px lines.
    let line = 20.0;
    for query in ["", "app"] {
        type_query(&launcher, query, cx);
        show_mascot_info(&launcher, cx);
        let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
        let overlay = cx
            .debug_bounds("mascot-info")
            .expect("the overlay is drawn");
        assert_eq!(overlay, card, "query {query:?}");

        // The padding keeps the text 32 px from the card's sides, and the
        // 144 characters need more than one line of the 616 px left.
        let text = cx
            .debug_bounds("mascot-info-text")
            .expect("the text is drawn");
        assert!(
            text.left() >= card.left() + px(32.) && text.right() <= card.right() - px(32.),
            "text {text:?} in card {card:?}"
        );
        let lines = f32::from(text.size.height) / line;
        assert!(
            lines >= 2.0 && lines.fract() == 0.0,
            "{lines} lines, query {query:?}"
        );
    }
}

#[gpui::test]
fn a_click_on_the_search_row_under_the_mascot_info_closes_it(cx: &mut TestAppContext) {
    use crate::windows::launcher::components::mascot_info_overlay::Phase;
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    show_mascot_info(&launcher, cx);
    let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
    // The middle of the search field, the overlay above it.
    let field = gpui::point(card.center().x, card.top() + px(SEARCH / 2.0));
    cx.simulate_click(field, gpui::Modifiers::none());
    let phase = launcher.read_with(cx, |launcher, cx| launcher.mascot_info.read(cx).phase());
    assert_eq!(phase, Phase::FadingOut);
}

// ---- icons ----

#[gpui::test]
fn icons_are_decoded_at_the_side_a_row_draws_them(cx: &mut TestAppContext) {
    let (_, cx) = launcher(backend(Vec::new()), cx);
    let row = torchsnap_ui_kit::components::list_entry::<String>(
        torchsnap_ui_kit::components::ListEntry {
            icon: Some(torchsnap_ui_kit::Icon::Asset("app.png".into())),
            ..torchsnap_ui_kit::components::ListEntry::new(
                "app",
                torchsnap_ui_kit::text::Line::sanitized("app"),
            )
        },
    );
    let drawn = crate::components::gadget_view::owner::tree_icons(&row);
    assert_eq!(drawn.len(), 1, "{drawn:?}");
    cx.update(|window, _| {
        let side_in_pixels = (drawn[0].1 * window.scale_factor()).round() as u32;
        assert_eq!(icon_pixel_size(window), side_in_pixels);
    });
}

#[gpui::test]
fn a_row_shows_its_asset_icon_s_picture_once_it_is_decoded(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    let icon = crate::test_support::mock_launcher::app_icon(std::path::Path::new("app.png"));
    let picture = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
        image::RgbaImage::new(1, 1),
    )]));
    launcher.update_in(cx, |launcher, window, cx| {
        let pixels = icon_pixel_size(window);
        let key = IconKey::new(icon.clone(), pixels);

        // While it loads, the row keeps the icon's box, empty.
        launcher.icons.mark_loading(key.clone());
        assert_eq!(
            launcher.row_icon(Some(&icon), pixels),
            RowIcon::Picture(None)
        );

        launcher
            .icons
            .finish(key, Some(Arc::clone(&picture)), window, cx);
        let RowIcon::Picture(Some(shown)) = launcher.row_icon(Some(&icon), pixels) else {
            panic!("the decoded picture");
        };
        assert!(Arc::ptr_eq(&shown, &picture));
    });
}

#[gpui::test]
fn a_row_without_a_picture_to_show_shows_the_fallback_heroicon(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    let fallback = RowIcon::Hero(torchsnap_ui::assets::FALLBACK_ICON_NAME.into());
    let failed = crate::test_support::mock_launcher::app_icon(std::path::Path::new("broken.png"));
    launcher.update_in(cx, |launcher, window, cx| {
        let pixels = icon_pixel_size(window);
        let key = IconKey::new(failed.clone(), pixels);
        launcher.icons.mark_loading(key.clone());
        launcher.icons.finish(key, None, window, cx);
        for icon in [None, Some(failed.clone())] {
            let drawn = launcher.row_icon(icon.as_ref(), pixels);
            assert_eq!(drawn, fallback, "{icon:?}");
        }
    });
}

#[gpui::test]
fn icons_are_requested_on_a_change_and_not_by_render(cx: &mut TestAppContext) {
    let icon = crate::test_support::mock_launcher::app_icon(std::path::Path::new("app.png"));
    let mut with_icon = entry(0, "app", &[]);
    with_icon.icon = Some(icon.clone());
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    let key = cx.update(|window, _| IconKey::new(icon, icon_pixel_size(window)));

    // A row that arrives without a notify, then a draw: render shows
    // the icon as loading but does not ask for it.
    launcher.update(cx, |launcher, _| {
        launcher.results.apply_batch(
            ResultSource::Gadget { id: gid("test") },
            hits::answered(vec![with_icon]),
            |_, _| true,
        );
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.icons.peek(&key).is_none())
    });

    launcher.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.icons.peek(&key).is_some())
    });
}

#[gpui::test]
fn a_data_url_icon_is_requested_like_an_asset_icon(cx: &mut TestAppContext) {
    let url = DataUrl::new("data:image/png;base64,AAAA".into()).expect("within the limit");
    let icon = EntryIcon::Data(url);
    let mut with_icon = entry(0, "app", &[]);
    with_icon.icon = Some(icon.clone());
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    let key = cx.update(|window, _| IconKey::new(icon, icon_pixel_size(window)));

    launcher.update(cx, |launcher, cx| {
        launcher.results.apply_batch(
            ResultSource::Gadget { id: gid("test") },
            hits::answered(vec![with_icon]),
            |_, _| true,
        );
        cx.notify();
    });
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.icons.peek(&key).is_some())
    });
}

#[gpui::test]
fn a_template_icon_is_drawn_from_its_file_and_never_loaded(cx: &mut TestAppContext) {
    let svg = std::path::Path::new("/usr/share/icons/Adwaita/symbolic/display-symbolic.svg");
    let template = torchsnap_gadget_services::images::icons::TemplateIcon::new(svg.into());
    let icon = EntryIcon::Template(template.expect("an absolute path"));
    let mut with_icon = entry(0, "Displays", &[]);
    with_icon.icon = Some(icon.clone());
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    let key = cx.update(|window, _| IconKey::new(icon.clone(), icon_pixel_size(window)));

    launcher.update(cx, |launcher, cx| {
        launcher.results.apply_batch(
            ResultSource::Gadget { id: gid("test") },
            hits::answered(vec![with_icon]),
            |_, _| true,
        );
        cx.notify();
    });
    cx.run_until_parked();

    launcher.update_in(cx, |launcher, window, _| {
        assert!(launcher.icons.peek(&key).is_none(), "no load was asked for");
        let drawn = launcher.row_icon(Some(&icon), icon_pixel_size(window));
        assert_eq!(drawn, RowIcon::Template(svg.into()));
    });
}

// ---- user stamps ----

fn stamps(backend: &TestBackend) -> Vec<u64> {
    std::mem::take(
        &mut *backend
            .stamps
            .lock()
            .expect("no test thread panics while holding the lock"),
    )
}

fn interactions(cx: &mut TestAppContext) -> crate::services::interaction::InteractionCounter {
    cx.update(|cx| {
        cx.default_global::<crate::services::interaction::InteractionCounter>()
            .clone()
    })
}

#[gpui::test]
fn an_action_runs_with_the_number_of_its_own_interaction(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("alpha", &[Slot::Primary])]));
    let counter = interactions(cx);
    let (launcher, vcx) = launcher(backend.clone(), cx);
    type_query(&launcher, "a", vcx);
    let before = counter.current();

    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();

    let after = counter.current();
    assert_eq!(stamps(&backend), [after]);
    assert_eq!(after, before + 1, "the action is one interaction");
}

/// The job of an action runs when the executor is next parked, which
/// a test keeps from happening until the user did something else.
#[gpui::test]
fn an_action_keeps_the_number_of_its_key_press_while_the_user_goes_on(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("alpha", &[Slot::Primary])]));
    let counter = interactions(cx);
    let (launcher, vcx) = launcher(backend.clone(), cx);
    type_query(&launcher, "a", vcx);
    let before = counter.current();

    vcx.update(|window, cx| {
        window.dispatch_keystroke(gpui::Keystroke::parse("enter").expect("a key"), cx)
    });
    launcher.update_in(vcx, |launcher, window, cx| {
        launcher.set_query("al", window, cx)
    });
    vcx.run_until_parked();

    let recorded = stamps(&backend);
    assert_eq!(recorded, [before + 1], "the number of the press itself");
    assert!(
        recorded[0] < counter.current(),
        "the typing after the press took later numbers"
    );
}

#[gpui::test]
fn typing_and_moving_the_selection_are_interactions(cx: &mut TestAppContext) {
    let backend = backend(entries(&[("alpha", &[]), ("able", &[]), ("abbey", &[])]));
    let counter = interactions(cx);
    let (launcher, vcx) = launcher(backend, cx);
    let start = counter.current();

    type_query(&launcher, "a", vcx);
    let typed = counter.current();
    vcx.simulate_keystrokes("down");
    let moved = counter.current();
    vcx.simulate_mouse_move(row_point(2), None, gpui::Modifiers::none());
    let hovered = counter.current();

    assert!(typed > start, "a changed query is an interaction");
    assert!(moved > typed, "a moved selection is an interaction");
    assert!(
        hovered > moved,
        "a row the pointer selects is an interaction"
    );
}

// ---- effects of background calls ----

fn apply_background(
    stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    effects: Vec<torchsnap_gadget_services::host_api::commands::types::Effect>,
    cx: &mut TestAppContext,
) {
    cx.update(|cx| gadget_effects::apply(&gid("calc"), stamp, effects, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn a_dismiss_with_the_stamp_of_the_latest_interaction_hides_the_launcher(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let stamp = interactions(cx).bump();

    apply_background(
        Some(stamp),
        vec![torchsnap_gadget_services::host_api::commands::types::Effect::Dismiss],
        cx,
    );

    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_dismiss_after_a_later_interaction_leaves_the_launcher(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let counter = interactions(cx);
    let stamp = counter.bump();
    counter.bump();

    apply_background(
        Some(stamp),
        vec![torchsnap_gadget_services::host_api::commands::types::Effect::Dismiss],
        cx,
    );

    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

/// What the warnings say about messages nobody saw.
fn unseen_messages(run: impl FnOnce()) -> Vec<String> {
    crate::test_support::log_capture::logged_during(run)
        .into_iter()
        .filter(|record| record.level == log::Level::Warn)
        .map(|record| {
            assert_eq!(record.field("gadget"), "calc");
            record.message
        })
        .collect()
}

fn message(text: &str) -> torchsnap_gadget_services::host_api::commands::types::Effect {
    torchsnap_gadget_services::host_api::commands::types::Effect::ShowMessage(text.into())
}

#[gpui::test]
fn messages_for_a_hidden_launcher_are_recorded_once_with_the_first_text(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let stamp = interactions(cx).bump();
    cx.update(lifecycle::dismiss);

    let warned = unseen_messages(|| {
        apply_background(
            Some(stamp),
            vec![
                message("No answer from https://host.test/a?key=s3cret"),
                message("again"),
            ],
            cx,
        );
    });

    assert_eq!(
        warned,
        [
            "Dropped a message of the gadget, 2 in all: the launcher is hidden. \
             It said: No answer from https://host.test/a"
        ]
    );
}

#[gpui::test]
fn a_message_after_a_later_interaction_is_recorded_with_its_text(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let counter = interactions(cx);
    let stamp = counter.bump();
    counter.bump();

    let warned =
        unseen_messages(|| apply_background(Some(stamp), vec![message("Lock failed")], cx));

    assert_eq!(
        warned,
        [
            "Dropped a message of the gadget, 1 in all: the user did something since. \
             It said: Lock failed"
        ]
    );
}

#[gpui::test]
fn a_message_behind_a_dismiss_is_recorded_with_its_text(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let stamp = interactions(cx).bump();

    let warned = unseen_messages(|| {
        apply_background(
            Some(stamp),
            vec![
                torchsnap_gadget_services::host_api::commands::types::Effect::Dismiss,
                message("Lock failed"),
            ],
            cx,
        );
    });

    assert_eq!(
        warned,
        [
            "Dropped a message of the gadget, 1 in all: the launcher is hidden. \
             It said: Lock failed"
        ]
    );
}

#[gpui::test]
fn a_message_the_launcher_shows_writes_no_warning(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let stamp = interactions(cx).bump();

    let warned =
        unseen_messages(|| apply_background(Some(stamp), vec![message("Lock failed")], cx));

    assert!(warned.is_empty(), "{warned:?}");
}

#[gpui::test]
fn a_dismiss_without_a_stamp_leaves_the_launcher(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);

    apply_background(
        None,
        vec![torchsnap_gadget_services::host_api::commands::types::Effect::Dismiss],
        cx,
    );

    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn an_effect_a_background_call_cannot_have_is_dropped_with_the_rest_applied(
    cx: &mut TestAppContext,
) {
    use torchsnap_gadget_services::host_api::commands::types::Effect;
    let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let stamp = interactions(cx).bump();

    // The launcher honours a dismiss and a message of a background
    // call only; the others go, and the effects after them still run.
    apply_background(
        Some(stamp),
        vec![
            Effect::RerunQuery,
            Effect::SetQuery("typed".into()),
            Effect::ReportProblem("late".into()),
        ],
        cx,
    );

    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
    let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
    assert_eq!(footer, None, "nothing of them reached the footer");

    apply_background(Some(stamp), vec![Effect::RerunQuery, Effect::Dismiss], cx);
    assert!(
        !cx.update(|cx| lifecycle::is_visible(cx)),
        "the dismiss after a dropped effect still applies"
    );
}

#[gpui::test]
fn effects_for_a_hidden_launcher_do_nothing(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    cx.update(lifecycle::dismiss);
    cx.run_until_parked();
    let stamp = interactions(cx).bump();

    apply_background(
        Some(stamp),
        vec![
            torchsnap_gadget_services::host_api::commands::types::Effect::Dismiss,
            torchsnap_gadget_services::host_api::commands::types::Effect::ShowMessage(
                "done".into(),
            ),
        ],
        cx,
    );

    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_launcher_shown_again_ignores_the_stamp_taken_before_it_was_hidden(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let stamp = interactions(cx).bump();
    cx.update(lifecycle::dismiss);
    cx.run_until_parked();
    cx.update(lifecycle::show);
    cx.run_until_parked();

    apply_background(
        Some(stamp),
        vec![
            torchsnap_gadget_services::host_api::commands::types::Effect::Dismiss,
            torchsnap_gadget_services::host_api::commands::types::Effect::ShowMessage(
                "late".into(),
            ),
        ],
        cx,
    );

    assert!(
        cx.update(|cx| lifecycle::is_visible(cx)),
        "the late dismiss must not close the reopened launcher"
    );
    let handle = cx.update(|cx| lifecycle::launcher_window(cx).expect("open"));
    let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
    assert_eq!(
        footer, None,
        "the late message must not reach the new footer"
    );
}

#[gpui::test]
fn dismissing_the_launcher_is_an_interaction(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let counter = interactions(cx);
    let before = counter.current();

    cx.update(lifecycle::dismiss);

    assert!(counter.current() > before);
}

#[gpui::test]
fn hiding_the_launcher_is_an_interaction(cx: &mut TestAppContext) {
    let (_handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let counter = interactions(cx);
    let before = counter.current();

    cx.update(lifecycle::hide);

    assert!(counter.current() > before);
}

#[gpui::test]
fn showing_the_launcher_is_an_interaction(cx: &mut TestAppContext) {
    let counter = interactions(cx);
    let (launcher, vcx) = launcher(backend(Vec::new()), cx);
    let before = counter.current();

    launcher.update_in(vcx, |launcher, window, cx| {
        launcher.prepare_show(window, cx)
    });

    assert!(counter.current() > before);
}

#[gpui::test]
fn a_message_shows_in_the_footer_under_the_name_of_its_gadget(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
    cx.update(|cx| {
        let fake = crate::test_support::gadgets::FakeGadgets::new(vec![
            crate::test_support::gadgets::bundled("calc", "Calculator"),
        ]);
        let settings = test_settings(cx);
        let model = crate::test_support::gadgets::gadgets_model(fake, settings, cx);
        cx.global_mut::<LauncherServices>().gadgets = model;
    });
    cx.run_until_parked();

    let stamp = interactions(cx).bump();
    apply_background(
        Some(stamp),
        vec![
            torchsnap_gadget_services::host_api::commands::types::Effect::ShowMessage(
                "lookup failed".into(),
            ),
        ],
        cx,
    );

    let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
    assert_eq!(footer.as_deref(), Some("Calculator: lookup failed"));
}

#[gpui::test]
fn a_message_without_a_live_stamp_never_reaches_the_footer(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let counter = interactions(cx);
    let stale = counter.bump();
    counter.bump();
    let message = || {
        vec![
            torchsnap_gadget_services::host_api::commands::types::Effect::ShowMessage(
                "late".into(),
            ),
        ]
    };

    apply_background(None, message(), cx);
    apply_background(Some(stale), message(), cx);

    let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
    assert_eq!(footer, None);
}

#[gpui::test]
fn a_message_of_a_gadget_the_launcher_does_not_know_shows_under_its_id(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(Vec::new()), cx);

    let stamp = interactions(cx).bump();
    apply_background(
        Some(stamp),
        vec![
            torchsnap_gadget_services::host_api::commands::types::Effect::ShowMessage(
                "lookup failed".into(),
            ),
        ],
        cx,
    );

    let footer = cx.update(|cx| handle.read(cx).expect("open").footer_text());
    assert_eq!(footer.as_deref(), Some("calc: lookup failed"));
}

// ---- window life ----

/// The launcher opened through the registry over the recording fake
/// platform. The test platform has no key window of its own, so the
/// launcher is made active as the macOS overlay's `show` makes it.
fn open_launcher(
    backend: Arc<TestBackend>,
    cx: &mut TestAppContext,
) -> (WindowHandle<Launcher>, torchsnap_platform::fake::Fake) {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    cx.update(|cx| {
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = test_settings(cx);
        let services = LauncherServices::without_gadgets(backend, launcher_session, settings, cx)
            .on_test_executor();
        cx.set_global(services);
        registry::register::<Launcher>(cx);
    });
    crate::shell::testing::open(OpenRequest::Launcher, cx).expect("the launcher opens");
    let handle = cx.update(|cx| lifecycle::launcher_window(cx).expect("the window is open"));
    cx.update(|cx| {
        handle
            .update(cx, |_, window, _| window.activate_window())
            .expect("the window exists");
    });
    cx.run_until_parked();
    (handle, fake)
}

#[gpui::test]
fn opening_the_launcher_never_activates_the_app(cx: &mut TestAppContext) {
    let recorder = cx.update(crate::test_support::surface::Recorder::install);
    let (_, fake) = open_launcher(backend(Vec::new()), cx);
    assert_eq!(recorder.activations(), 0);
    let calls = fake.calls();
    assert!(calls.contains(&"OverlayWindow::prepare".to_owned()));
    assert!(calls.contains(&"OverlayWindow::show".to_owned()));
    assert!(!calls.iter().any(|call| call.contains("deactivate_app")));
}

#[gpui::test]
fn losing_key_status_closes_the_launcher_through_the_registry(cx: &mut TestAppContext) {
    let (_, _fake) = open_launcher(backend(Vec::new()), cx);
    assert!(cx.update(|cx| lifecycle::is_visible(cx)));

    // Another window taking key status takes it from the launcher.
    let other = cx.add_empty_window();
    other.update(|window, _| window.activate_window());
    cx.run_until_parked();

    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
    assert!(cx.update(|cx| lifecycle::launcher_window(cx)).is_none());
}

#[gpui::test]
fn a_mouse_down_outside_the_card_dismisses_and_resets(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "alpha", &mut window);

    // The shadow padding to the left of the card is part of the window.
    window.simulate_mouse_down(
        gpui::point(px(10.), px(CARD_TOP_OFFSET + 10.)),
        MouseButton::Left,
        gpui::Modifiers::none(),
    );
    window.run_until_parked();

    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_mouse_down_inside_the_card_keeps_the_launcher_open(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(Vec::new()), cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    window.simulate_mouse_down(
        gpui::point(px(SHADOW_PADDING + 40.), px(CARD_TOP_OFFSET + 20.)),
        MouseButton::Left,
        gpui::Modifiers::none(),
    );
    window.run_until_parked();
    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

/// The window of `open_launcher` as a context that keys and mouse
/// reach.
fn window_of(
    handle: WindowHandle<Launcher>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, VisualTestContext) {
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    (launcher, window)
}

#[gpui::test]
fn a_successful_action_dismisses_the_launcher_and_empties_it(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(
        backend(entries(&[("dismissing entry", &[Slot::Primary])])),
        cx,
    );
    let (launcher, mut window) = window_of(handle, cx);
    type_query(&launcher, "dismissing", &mut window);

    window.simulate_keystrokes("enter");
    window.run_until_parked();

    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
    // The session keeps no query: the next show starts empty.
    let snapshot = cx.update(lifecycle::snapshot);
    assert_eq!(snapshot.query, "");
}

#[gpui::test]
fn hiding_clears_the_footer_error(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(entries(&[("failing", &[Slot::Primary])])), cx);
    let (launcher, mut window) = window_of(handle, cx);
    type_query(&launcher, "failing", &mut window);
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    launcher.read_with(&window, |launcher, _| {
        assert!(launcher.footer_line.is_some())
    });

    cx.update(lifecycle::hide);
    cx.update(lifecycle::show);
    cx.run_until_parked();

    let reopened = cx.update(|cx| {
        lifecycle::launcher_window(cx)
            .expect("the launcher shows again")
            .read(cx)
            .expect("open")
            .footer_text()
    });
    assert_eq!(reopened, None);
}

/// Hands every search's sink to the test, which answers when it
/// likes.
#[derive(Default)]
pub(in crate::windows::launcher) struct HeldSearches {
    sinks: Mutex<Vec<crate::ports::launcher::SearchSink>>,
    /// How many actions ran.
    pub(in crate::windows::launcher) executed: std::sync::atomic::AtomicUsize,
}

impl LauncherPort for HeldSearches {
    fn search(&self, _query: String, sink: crate::ports::launcher::SearchSink) -> SearchHandle {
        self.sinks
            .lock()
            .expect("no test thread panics while holding the lock")
            .push(sink);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &EntryRef,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, torchsnap_base::error::SharedError> {
        self.executed
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: Slot,
        _: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<PostAction, torchsnap_base::error::SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
        None
    }

    // A test port opens no view.
    fn open_view(
        &self,
        _: &torchsnap_gadget_manifest::GadgetId,
        _: crate::ports::launcher::OpenView,
        _: crate::ports::launcher::ViewSink,
    ) -> Result<Box<dyn crate::ports::launcher::ViewHandle>, crate::ports::launcher::OpenRefused>
    {
        Err(crate::ports::launcher::OpenRefused::Closed)
    }
}

/// A launcher over `port` whose search for "a" is running, with the
/// rows `alpha` and `beta` of source "test" shown and `alpha`
/// selected.
pub(in crate::windows::launcher) fn launcher_with_rows<'a>(
    port: &Arc<HeldSearches>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = test_settings(cx);
        let services =
            LauncherServices::without_gadgets(port.clone(), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
    });
    let (launcher, cx) = cx.add_window_view(Launcher::new);
    type_query(&launcher, "a", cx);
    send(
        port,
        SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(entries(&[
                ("alpha", &[Slot::Primary]),
                ("beta", &[Slot::Primary]),
            ])),
        },
        cx,
    );
    (launcher, cx)
}

/// Sends `message` into the search the launcher started last.
pub(in crate::windows::launcher) fn send(
    port: &HeldSearches,
    message: SearchMessage,
    cx: &mut VisualTestContext,
) {
    {
        let sinks = port
            .sinks
            .lock()
            .expect("no test thread panics while holding the lock");
        sinks.last().expect("a search is running")(message);
    }
    cx.run_until_parked();
}

fn row_titles(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Vec<String> {
    launcher.read_with(cx, |launcher, _| {
        launcher.results.rows().map(|entry| entry.title).collect()
    })
}

#[gpui::test]
fn a_refresh_replaces_the_rows_of_its_source_and_keeps_the_others(cx: &mut TestAppContext) {
    let port = Arc::new(HeldSearches::default());
    let (launcher, vcx) = launcher_with_rows(&port, cx);
    send(
        &port,
        SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("other") },
            entries: hits::answered(vec![SourcedEntry {
                source: gid("other"),
                ..entry(5, "gamma", &[])
            }]),
        },
        vcx,
    );

    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(entries(&[("alpha", &[Slot::Primary]), ("delta", &[])])),
        },
        vcx,
    );

    assert_eq!(row_titles(&launcher, vcx), ["alpha", "delta", "gamma"]);
}

#[gpui::test]
fn a_refresh_keeps_the_gadgets_order_of_equal_scores_and_the_moved_selection(
    cx: &mut TestAppContext,
) {
    let port = Arc::new(HeldSearches::default());
    let (launcher, vcx) = launcher_with_rows(&port, cx);
    let unscored = |titles: &[&str]| -> Vec<SourcedEntry> {
        titles
            .iter()
            .map(|title| SourcedEntry {
                score: 0,
                ..entry(0, title, &[Slot::Primary])
            })
            .collect()
    };
    send(
        &port,
        SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(unscored(&["zeta", "alpha", "mu"])),
        },
        vcx,
    );
    vcx.simulate_keystrokes("down");

    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(unscored(&["new", "zeta", "alpha", "mu"])),
        },
        vcx,
    );

    assert_eq!(row_titles(&launcher, vcx), ["new", "zeta", "alpha", "mu"]);
    launcher.read_with(vcx, |launcher, _| {
        assert_eq!(
            launcher
                .selected_entry()
                .map(|entry| entry.title)
                .as_deref(),
            Some("alpha")
        );
    });
}

#[gpui::test]
fn an_action_right_after_the_selected_row_changed_is_ignored_and_says_why(cx: &mut TestAppContext) {
    let port = Arc::new(HeldSearches::default());
    let (launcher, vcx) = launcher_with_rows(&port, cx);

    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(entries(&[("aardvark", &[Slot::Primary]), ("beta", &[])])),
        },
        vcx,
    );
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();

    assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 0);
    launcher.read_with(vcx, |launcher, _| {
        assert_eq!(
            launcher.footer_line,
            Some(FooterLine::warning("Changed, press again"))
        );
    });
}

#[gpui::test]
fn the_action_runs_once_the_changed_row_has_been_there_for_400_ms(cx: &mut TestAppContext) {
    let port = Arc::new(HeldSearches::default());
    let (_launcher, vcx) = launcher_with_rows(&port, cx);
    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(entries(&[("aardvark", &[Slot::Primary]), ("beta", &[])])),
        },
        vcx,
    );
    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(399));
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 0);

    vcx.executor()
        .advance_clock(std::time::Duration::from_millis(1));
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();

    assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[gpui::test]
fn a_refresh_that_leaves_the_selected_row_as_it_was_does_not_hold_the_action_back(
    cx: &mut TestAppContext,
) {
    let port = Arc::new(HeldSearches::default());
    let (_launcher, vcx) = launcher_with_rows(&port, cx);

    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(entries(&[
                ("alpha", &[Slot::Primary]),
                ("beta", &[Slot::Primary]),
                ("alphabet", &[]),
            ])),
        },
        vcx,
    );
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();

    assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[gpui::test]
fn a_new_action_slot_on_the_selected_row_counts_as_a_changed_row(cx: &mut TestAppContext) {
    let port = Arc::new(HeldSearches::default());
    let (_launcher, vcx) = launcher_with_rows(&port, cx);

    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(entries(&[
                ("alpha", &[Slot::Primary, Slot::Copy]),
                ("beta", &[Slot::Primary]),
            ])),
        },
        vcx,
    );
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();

    assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[gpui::test]
fn a_late_answer_of_a_superseded_search_is_ignored(cx: &mut TestAppContext) {
    let port = Arc::new(HeldSearches::default());
    cx.update(|cx| {
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = test_settings(cx);
        let services =
            LauncherServices::without_gadgets(port.clone(), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
    });
    let (launcher, cx) = cx.add_window_view(Launcher::new);
    type_query(&launcher, "a", cx);
    type_query(&launcher, "ab", cx);

    let answer = |sink: usize, title: &str| {
        let sinks = port
            .sinks
            .lock()
            .expect("no test thread panics while holding the lock");
        sinks[sink](SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(vec![entry(0, title, &[])]),
        });
        sinks[sink](SearchMessage::Done);
    };
    // The newer search answers first, then the older one, late.
    answer(1, "answer to ab");
    cx.run_until_parked();
    answer(0, "answer to a");
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, _| {
        let titles: Vec<String> = launcher.results.rows().map(|entry| entry.title).collect();
        assert_eq!(titles, ["answer to ab"]);
        assert!(!launcher.searching);
    });
}

// ---- control channel ----

#[gpui::test]
fn status_reports_a_hidden_and_a_shown_launcher(cx: &mut TestAppContext) {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    cx.update(|cx| {
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = test_settings(cx);
        let services =
            LauncherServices::without_gadgets(backend(Vec::new()), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
        registry::register::<Launcher>(cx);
    });

    let hidden = cx.update(lifecycle::status);
    assert!((hidden.visible, hidden.focused, hidden.ready) == (false, false, true));

    cx.update(lifecycle::show);
    cx.run_until_parked();
    let shown = cx.update(lifecycle::status);
    assert!(shown.visible);
}

#[gpui::test]
fn the_snapshot_reports_query_results_and_selection(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(
        backend(entries(&[
            ("alpha one", &[Slot::Primary]),
            ("alpha two", &[]),
        ])),
        cx,
    );
    let (launcher, mut window) = window_of(handle, cx);
    type_query(&launcher, "alpha", &mut window);
    window.simulate_keystrokes("down");

    let snapshot = cx.update(lifecycle::snapshot);
    assert_eq!(snapshot.query, "alpha");
    assert!(!snapshot.searching);
    let titles: Vec<&str> = snapshot
        .results
        .iter()
        .map(|entry| entry.title.as_str())
        .collect();
    assert_eq!(titles, ["alpha one", "alpha two"]);
    assert_eq!(snapshot.results[0].source, "test");
    assert_eq!(snapshot.selected_index, Some(1));
    assert!(snapshot.input_focused);
    assert!(snapshot.inline_view.is_none() && snapshot.gadget_view.is_none());
}

#[gpui::test]
fn the_snapshot_names_each_entrys_icon_and_filled_slots(cx: &mut TestAppContext) {
    let mut with_icons = entries(&[
        ("alpha app", &[Slot::Primary, Slot::Reveal]),
        ("alpha cog", &[]),
        ("alpha mood", &[]),
        ("alpha plain", &[]),
    ]);
    with_icons[0].icon = Some(crate::test_support::mock_launcher::app_icon(
        std::path::Path::new("/cache/icons/alpha.webp"),
    ));
    with_icons[1].icon = Some(EntryIcon::Hero("cog-6-tooth".into()));
    with_icons[2].icon = Some(EntryIcon::Emoji("x".into()));
    let (_window, _fake) = open_launcher(backend(with_icons), cx);

    cx.update(|cx| lifecycle::set_query("alpha".into(), cx));
    cx.run_until_parked();

    let results = cx.update(lifecycle::snapshot).results;
    let icons: Vec<Option<&str>> = results.iter().map(|entry| entry.icon.as_deref()).collect();
    assert_eq!(
        icons,
        [
            Some("asset:app-torchsnap-launcher/cache/icons/alpha.webp"),
            Some("heroicon:cog-6-tooth"),
            Some("emoji:x"),
            None
        ]
    );
    assert_eq!(results[0].actions, ["primary", "reveal"]);
    assert!(results[3].actions.is_empty());
}

#[gpui::test]
fn a_query_set_through_the_control_channel_runs_its_search(cx: &mut TestAppContext) {
    let (_window, _fake) = open_launcher(backend(entries(&[("alpha one", &[])])), cx);

    cx.update(|cx| lifecycle::set_query("alpha".into(), cx));
    cx.run_until_parked();

    let snapshot = cx.update(lifecycle::snapshot);
    assert_eq!(snapshot.query, "alpha");
    assert_eq!(snapshot.results.len(), 1);
}

#[gpui::test]
fn without_a_window_a_query_waits_and_the_snapshot_shows_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = test_settings(cx);
        let services =
            LauncherServices::without_gadgets(backend(Vec::new()), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
    });

    cx.update(|cx| lifecycle::set_query("waiting".into(), cx));
    let snapshot = cx.update(lifecycle::snapshot);
    assert_eq!(snapshot.query, "waiting");
    assert!(!snapshot.content_visible && !snapshot.input_focused);
    assert!(snapshot.results.is_empty());
    assert!(!cx.update(|cx| lifecycle::status(cx).visible));

    // Dismissing a launcher that is not open drops the waiting query.
    cx.update(lifecycle::dismiss);
    assert_eq!(cx.update(lifecycle::snapshot).query, "");
}

#[gpui::test]
fn hide_keeps_the_query_and_dismiss_drops_it(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
    let (launcher, mut window) = window_of(handle, cx);
    type_query(&launcher, "alpha", &mut window);

    cx.update(lifecycle::hide);
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
    assert_eq!(cx.update(lifecycle::snapshot).query, "alpha");

    cx.update(lifecycle::show);
    cx.run_until_parked();
    cx.update(lifecycle::dismiss);
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
    assert_eq!(cx.update(lifecycle::snapshot).query, "");
}

#[gpui::test]
fn dismissing_twice_removes_the_window_once(cx: &mut TestAppContext) {
    // A dismiss that runs for a window that is already gone finds
    // nothing to remove and does not draw a second mascot.
    let (_, _fake) = open_launcher(backend(Vec::new()), cx);
    cx.update(|cx| {
        lifecycle::dismiss(cx);
        lifecycle::dismiss(cx);
    });
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
    cx.executor().advance_clock(window::FADE_OUT_DURATION * 2);
    cx.run_until_parked();
    assert!(
        cx.windows()
            .iter()
            .all(|window| window.downcast::<Launcher>().is_none())
    );
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

fn windows_of_the_launcher(cx: &TestAppContext) -> usize {
    cx.windows()
        .iter()
        .filter(|window| window.downcast::<Launcher>().is_some())
        .count()
}

fn shown(fake: &torchsnap_platform::fake::Fake) -> usize {
    fake.calls()
        .iter()
        .filter(|call| *call == "OverlayWindow::show")
        .count()
}

#[gpui::test]
fn hiding_fades_the_window_out_before_removing_it(cx: &mut TestAppContext) {
    let (_, _fake) = open_launcher(backend(Vec::new()), cx);
    cx.update(lifecycle::hide);
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)), "hidden at once");
    assert_eq!(windows_of_the_launcher(cx), 1, "still drawn while it fades");

    cx.executor().advance_clock(window::FADE_OUT_DURATION / 2);
    cx.run_until_parked();
    assert_eq!(windows_of_the_launcher(cx), 1);
    cx.executor().advance_clock(window::FADE_OUT_DURATION);
    cx.run_until_parked();
    assert_eq!(windows_of_the_launcher(cx), 0);
}

#[gpui::test]
fn reduce_motion_removes_the_window_at_once(cx: &mut TestAppContext) {
    let (_, _fake) = open_launcher(backend(Vec::new()), cx);
    cx.update(|cx| theme::Theme::set_reduce_motion(true, cx));
    cx.update(lifecycle::hide);
    cx.run_until_parked();
    assert_eq!(windows_of_the_launcher(cx), 0);
}

#[gpui::test]
fn a_show_during_the_fade_out_opens_a_new_window_and_removes_the_fading_one(
    cx: &mut TestAppContext,
) {
    let (handle, fake) = open_launcher(backend(Vec::new()), cx);
    let before = shown(&fake);
    cx.update(lifecycle::hide);
    cx.update(lifecycle::show);
    cx.run_until_parked();
    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
    assert_eq!(
        cx.update(|cx| registry::created_count(crate::shell::spec::WindowId::Launcher, cx)),
        2,
        "no second window was created"
    );
    assert_eq!(shown(&fake), before + 1, "the new panel was not presented");
    assert_eq!(
        windows_of_the_launcher(cx),
        1,
        "the fading window is still there"
    );
    let replacement = cx.update(|cx| lifecycle::launcher_window(cx).expect("open"));
    assert_ne!(replacement, handle, "the fading window came back");

    cx.executor().advance_clock(window::FADE_OUT_DURATION * 3);
    cx.run_until_parked();
    assert_eq!(
        windows_of_the_launcher(cx),
        1,
        "the fade-out of the removed window closed the new one"
    );
    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_toggle_during_the_fade_out_shows_the_launcher(cx: &mut TestAppContext) {
    let (_, _fake) = open_launcher(backend(Vec::new()), cx);
    cx.update(lifecycle::hide);
    cx.update(lifecycle::toggle);
    cx.run_until_parked();
    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

/// A window the user's focus can move to.
struct Elsewhere;

impl gpui::Render for Elsewhere {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div()
    }
}

/// Moves the focus to another window, which hides the launcher.
fn move_focus_away(cx: &mut TestAppContext) {
    let other = cx.add_window(|_, _| Elsewhere);
    cx.update(|cx| {
        other
            .update(cx, |_, window, _| window.activate_window())
            .expect("the window exists");
    });
    cx.run_until_parked();
}

/// The grace a desktop whose shortcut takes the focus gives the toggle.
const SHORTCUT_GRACE: std::time::Duration = std::time::Duration::from_millis(750);

// A desktop shortcut that takes the focus from the launcher before the app
// is asked to toggle it.
#[gpui::test]
fn a_toggle_right_after_a_focus_loss_keeps_the_launcher_hidden(cx: &mut TestAppContext) {
    let (_, fake) = open_launcher(backend(Vec::new()), cx);
    fake.state().focus_loss_toggle_grace = SHORTCUT_GRACE;
    move_focus_away(cx);
    assert!(
        !cx.update(|cx| lifecycle::is_visible(cx)),
        "the focus loss hides the launcher"
    );

    cx.update(lifecycle::toggle);
    cx.run_until_parked();

    assert!(
        !cx.update(|cx| lifecycle::is_visible(cx)),
        "the toggle that follows the focus loss keeps the launcher hidden"
    );
}

// Without a grace, as where a shortcut takes no focus, a toggle right after
// a focus loss is a new request to show the launcher.
#[gpui::test]
fn a_toggle_right_after_a_focus_loss_without_a_grace_shows_the_launcher(cx: &mut TestAppContext) {
    let (_, _fake) = open_launcher(backend(Vec::new()), cx);
    move_focus_away(cx);

    cx.update(lifecycle::toggle);
    cx.run_until_parked();

    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_second_toggle_after_a_focus_loss_shows_the_launcher(cx: &mut TestAppContext) {
    let (_, fake) = open_launcher(backend(Vec::new()), cx);
    fake.state().focus_loss_toggle_grace = SHORTCUT_GRACE;
    move_focus_away(cx);
    cx.update(lifecycle::toggle);

    cx.update(lifecycle::toggle);
    cx.run_until_parked();

    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_toggle_after_the_grace_shows_the_launcher(cx: &mut TestAppContext) {
    let (_, fake) = open_launcher(backend(Vec::new()), cx);
    fake.state().focus_loss_toggle_grace = SHORTCUT_GRACE;
    move_focus_away(cx);
    cx.executor().advance_clock(SHORTCUT_GRACE * 2);

    cx.update(lifecycle::toggle);
    cx.run_until_parked();

    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_kept_query_stays_on_screen_when_the_launcher_returns(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
    let (launcher, mut window) = window_of(handle, cx);
    type_query(&launcher, "alpha", &mut window);

    cx.update(lifecycle::hide);
    cx.update(lifecycle::show);
    cx.run_until_parked();
    let snapshot = cx.update(lifecycle::snapshot);
    assert_eq!(snapshot.query, "alpha");
    assert_eq!(snapshot.results.len(), 1, "the results were emptied");
}

#[gpui::test]
fn a_dismissed_launcher_shown_during_the_fade_out_opens_empty(cx: &mut TestAppContext) {
    let (handle, _fake) = open_launcher(backend(entries(&[("alpha", &[])])), cx);
    let (launcher, mut window) = window_of(handle, cx);
    type_query(&launcher, "alpha", &mut window);

    cx.update(lifecycle::dismiss);
    // The fading window keeps what it showed.
    assert_eq!(
        launcher.read_with(&window, |launcher, _| launcher.query.clone()),
        "alpha"
    );
    cx.update(lifecycle::show);
    cx.run_until_parked();
    let snapshot = cx.update(lifecycle::snapshot);
    assert_eq!(snapshot.query, "");
    assert!(snapshot.results.is_empty());
}

#[gpui::test]
fn a_launcher_that_fades_out_runs_no_action_and_takes_no_input(cx: &mut TestAppContext) {
    let test_backend = backend(entries(&[("alpha", &[Slot::Primary])]));
    let (handle, _fake) = open_launcher(test_backend.clone(), cx);
    let (launcher, mut window) = window_of(handle, cx);
    type_query(&launcher, "alpha", &mut window);

    cx.update(lifecycle::hide);
    window.simulate_keystrokes("enter");
    window.simulate_input("x");
    window.run_until_parked();
    assert!(
        executed(&test_backend).is_empty(),
        "an action ran while the launcher faded out"
    );
    assert_eq!(
        launcher.read_with(&window, |launcher, _| launcher.query.clone()),
        "alpha"
    );
}

#[gpui::test]
fn a_query_that_waited_for_the_window_is_in_the_new_window(cx: &mut TestAppContext) {
    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    cx.update(|cx| {
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = test_settings(cx);
        let services =
            LauncherServices::without_gadgets(backend(Vec::new()), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
        registry::register::<Launcher>(cx);
        lifecycle::set_query("waiting".into(), cx);
        lifecycle::show(cx);
    });
    cx.run_until_parked();
    let query = cx.update(|cx| {
        let handle = lifecycle::launcher_window(cx).expect("open");
        handle.read(cx).expect("open").query.clone()
    });
    assert_eq!(query, "waiting");
}

// ---- key table ----

#[gpui::test]
fn every_launcher_binding_has_a_handler(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    launcher.update_in(cx, |launcher, window, cx| {
        let focus = launcher.input.focus_handle(cx);
        // A `NoAction` runs nothing: it only keeps the bindings it outranks
        // from the key.
        for binding in bindings(gpui::OperatingSystem::Mac, cx)
            .into_iter()
            .chain(crate::app::keymap::text_field_keys().bindings(gpui::OperatingSystem::Mac))
            .filter(|binding| !binding.action().as_any().is::<gpui::NoAction>())
        {
            assert!(
                window.is_action_available_in(binding.action(), &focus, cx),
                "{} has no handler in the launcher",
                binding.action().name()
            );
        }
    });
}

#[test]
fn the_five_readline_keys_are_bound_in_the_input() {
    let keys: Vec<(String, String)> = crate::app::keymap::text_field_keys()
        .bindings(gpui::OperatingSystem::Mac)
        .iter()
        .filter(|binding| binding.keystrokes()[0].inner().modifiers.control)
        .map(|binding| {
            (
                binding.keystrokes()[0]
                    .inner()
                    .unparse(torchsnap_ui::keys::host_os()),
                binding.action().name().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        keys,
        [
            ("ctrl-a", "text::Home"),
            ("ctrl-e", "text::End"),
            ("ctrl-u", "text::DeleteToStart"),
            ("ctrl-k", "text::DeleteToEnd"),
            ("ctrl-w", "text::DeleteToPreviousWhitespace"),
        ]
        .map(|(key, action)| (key.to_owned(), action.to_owned()))
    );
}

// ---- frame signal ----

fn content_visible(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.snapshot(true, window, cx).content_visible
    })
}

#[gpui::test]
fn content_becomes_visible_with_the_first_frame_after_show(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
    // The test platform draws on every flush but delivers frames only
    // on request, so a draw alone does not count as a frame.
    cx.run_until_parked();
    assert!(!content_visible(&launcher, cx));

    let delivered = cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(delivered, 1);
    assert!(content_visible(&launcher, cx));

    // The next show waits for its own frame.
    launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
    assert!(!content_visible(&launcher, cx));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(content_visible(&launcher, cx));
}

#[gpui::test]
fn a_hidden_launcher_reports_no_content(cx: &mut TestAppContext) {
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    launcher.update_in(cx, |launcher, window, cx| launcher.prepare_show(window, cx));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    let hidden = launcher.update_in(cx, |launcher, window, cx| {
        launcher.snapshot(false, window, cx).content_visible
    });
    assert!(!hidden);
}

// ---- mascot info overlay ----

fn show_a_mascot_with_alt(launcher: &Entity<Launcher>, alt: &str, cx: &mut VisualTestContext) {
    let name = figure::image_name("original", 192);
    let prepared = PreparedMascot {
        mode: figure::MascotMode::Center,
        variant: "original".into(),
        info: Some(figure::MascotInfo {
            alt: alt.into(),
            character: "original".into(),
            group: "Core".into(),
            nsfw: false,
            occasions: Vec::new(),
            ground_anchor: None,
            box_left: None,
        }),
        image: figure::decode(&dir_store(), &name, false).expect("the export has the file"),
        file_size: 192,
        random: true,
    };
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_mascot(Some(prepared), window, cx);
    });
    cx.run_until_parked();
}

fn double_click_on_the_mascot(click_count: usize, cx: &mut VisualTestContext) {
    // Bottom centre anchored: the image's middle is 96 px above the
    // feet line, which is 10.1 px below the card's top edge.
    let position = gpui::point(
        px(SHADOW_PADDING + CARD_WIDTH / 2.0),
        px(CARD_TOP_OFFSET + 10.1 - 96.0),
    );
    cx.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position,
        modifiers: gpui::Modifiers::none(),
        click_count,
        first_mouse: false,
    });
}

#[gpui::test]
fn a_double_click_on_the_mascot_opens_the_info_overlay(cx: &mut TestAppContext) {
    use crate::windows::launcher::components::mascot_info_overlay::Phase;
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    show_a_mascot_with_alt(&launcher, "Snappy waves.", cx);
    let phase = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, cx| launcher.mascot_info.read(cx).phase())
    };
    assert_eq!(phase(&launcher, cx), Phase::Hidden);
    double_click_on_the_mascot(1, cx);
    assert_eq!(
        phase(&launcher, cx),
        Phase::Hidden,
        "one click is not enough"
    );
    double_click_on_the_mascot(2, cx);
    assert_eq!(phase(&launcher, cx), Phase::Shown);
}

#[gpui::test]
fn a_mascot_without_alt_text_opens_no_overlay(cx: &mut TestAppContext) {
    use crate::windows::launcher::components::mascot_info_overlay::Phase;
    let (launcher, cx) = launcher(backend(Vec::new()), cx);
    show_a_mascot_with_alt(&launcher, "", cx);
    double_click_on_the_mascot(2, cx);
    let phase = launcher.read_with(cx, |launcher, cx| launcher.mascot_info.read(cx).phase());
    assert_eq!(phase, Phase::Hidden);
}

// ---- the footer's one line and the list of its hidden hints ----

/// A title that fills most of the footer's line: the primary and the
/// secondary hint of an entry with every slot are named after it, so the
/// footer cannot hold its six hints on one line.
const WIDE_TITLE: &str = "wide entry whose title fills most of the footer line";

/// A launcher over `titles` after the query "wide". The first entry fills
/// every slot, so its footer hides some of its hints.
fn launcher_with_hidden_hints<'a>(
    titles: &[&str],
    cx: &'a mut TestAppContext,
) -> (
    Arc<TestBackend>,
    Entity<Launcher>,
    &'a mut VisualTestContext,
) {
    let mut list: Vec<(&str, &[Slot])> = vec![(WIDE_TITLE, &ALL_SLOTS)];
    list.extend(titles.iter().map(|title| (*title, &[][..])));
    let backend = backend(entries(&list));
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "wide", cx);
    (backend, launcher, cx)
}

/// How many of the five other hints of the first entry the footer draws.
fn shown_footer_hints(cx: &mut VisualTestContext) -> usize {
    (0..5)
        .filter(|index| {
            let name: &'static str = Box::leak(format!("launcher-footer-{index}").into());
            cx.debug_bounds(name).is_some()
        })
        .count()
}

fn hover_the_more_hint(cx: &mut VisualTestContext) {
    let more = cx
        .debug_bounds("launcher-footer-more")
        .expect("the footer hides hints");
    cx.simulate_mouse_move(more.center(), None, gpui::Modifiers::none());
}

/// The slots of the other hints of an entry with every slot, in the order
/// of the footer.
const OTHER_SLOTS: [Slot; 5] = [
    Slot::Secondary,
    Slot::Copy,
    Slot::Reveal,
    Slot::Delete,
    Slot::OpenSettings,
];

#[gpui::test]
fn a_click_on_the_row_of_a_hidden_hint_runs_the_slot_like_its_key(cx: &mut TestAppContext) {
    let (backend, _, cx) = launcher_with_hidden_hints(&[], cx);
    let shown = shown_footer_hints(cx);
    assert!(shown < 5, "{shown} of 5 hints fit");
    hover_the_more_hint(cx);

    let first_hidden = cx
        .debug_bounds("launcher-footer-hidden-0")
        .expect("the list holds the first hidden hint");
    cx.simulate_click(first_hidden.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        executed(&backend),
        [(WIDE_TITLE.to_owned(), OTHER_SLOTS[shown])]
    );
}

#[gpui::test]
fn the_key_of_a_hidden_hint_still_runs_its_slot(cx: &mut TestAppContext) {
    let (backend, _, cx) = launcher_with_hidden_hints(&[], cx);
    assert!(shown_footer_hints(cx) < 5);

    cx.simulate_keystrokes("cmd-,");

    assert_eq!(
        executed(&backend),
        [(WIDE_TITLE.to_owned(), Slot::OpenSettings)]
    );
}

#[gpui::test]
fn a_click_on_the_list_outside_the_card_runs_the_row_and_keeps_the_launcher(
    cx: &mut TestAppContext,
) {
    let backend = backend(entries(&[(WIDE_TITLE, &ALL_SLOTS)]));
    let (handle, _fake) = open_launcher(backend.clone(), cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "wide", &mut window);
    hover_the_more_hint(&mut window);

    // The card holds one row, so the list reaches out of it, over the
    // window's transparent part, where a click on the window itself
    // dismisses.
    let card = window
        .debug_bounds("launcher-card")
        .expect("the card is drawn");
    let outside_the_card = (0..5)
        .filter_map(|index| {
            let name: &'static str = Box::leak(format!("launcher-footer-hidden-{index}").into());
            window.debug_bounds(name)
        })
        .map(|row| row.center())
        .find(|centre| !card.contains(centre))
        .expect("a row of the list stands outside the card");

    window.simulate_mouse_move(outside_the_card, None, gpui::Modifiers::none());
    assert!(
        window.debug_bounds("popover-content").is_some(),
        "the pointer left the card for the list, and the list stays open"
    );
    window.simulate_click(outside_the_card, gpui::Modifiers::none());
    window.run_until_parked();

    assert!(!executed(&backend).is_empty(), "the click ran the slot");
    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn the_pointer_over_the_list_selects_no_result_row(cx: &mut TestAppContext) {
    let (_, launcher, cx) = launcher_with_hidden_hints(&["wide second", "wide third"], cx);
    hover_the_more_hint(cx);
    let list = cx
        .debug_bounds("popover-content")
        .expect("the list is open");
    // The list's bottom edge is over the third row, which ends where the
    // footer begins.
    let over_the_third_row = gpui::point(list.center().x, list.bottom() - px(5.));
    assert!(list.contains(&over_the_third_row));

    cx.simulate_mouse_move(over_the_third_row, None, gpui::Modifiers::none());

    assert_eq!(selected(&launcher, cx), 0);
}

#[gpui::test]
fn a_one_row_card_shows_the_list_whole_inside_the_window(cx: &mut TestAppContext) {
    let (_, _, cx) = launcher_with_hidden_hints(&[], cx);
    let hidden = 5 - shown_footer_hints(cx);
    hover_the_more_hint(cx);
    let list = cx
        .debug_bounds("popover-content")
        .expect("the list is open");
    let window = cx
        .update(|window, _| gpui::Bounds::new(gpui::point(px(0.), px(0.)), window.viewport_size()));
    assert!(
        list.top() >= window.top() && list.bottom() <= window.bottom(),
        "{list:?} leaves the window {window:?}"
    );
    // A row cut by the list's edge would mean the list scrolls in less
    // room than its rows need.
    for index in 0..hidden {
        let name: &'static str = Box::leak(format!("launcher-footer-hidden-{index}").into());
        let row = cx.debug_bounds(name).expect("the list holds the row");
        assert!(
            row.top() >= list.top() && row.bottom() <= list.bottom(),
            "row {index} at {row:?} is cut by {list:?}"
        );
    }
}

/// GPUI asks the window manager for a title bar and border unless the
/// window says it draws its own frame, and the launcher draws none.
#[gpui::test]
fn the_launcher_asks_no_window_manager_for_a_frame_on_linux(cx: &mut TestAppContext) {
    let options = cx.update(|cx| <Launcher as crate::shell::spec::WindowSpec>::options(&(), cx));
    let wants_client_frame = matches!(
        options.window_decorations,
        Some(gpui::WindowDecorations::Client)
    );
    assert_eq!(wants_client_frame, cfg!(target_os = "linux"));
    if cfg!(target_os = "macos") {
        assert!(options.window_decorations.is_none());
    }
}

#[gpui::test]
fn refreshed_catalogs_replace_their_rows_and_keep_the_moved_selection(cx: &mut TestAppContext) {
    let port = Arc::new(HeldSearches::default());
    let (launcher, vcx) = launcher_with_rows(&port, cx);
    let catalog = |titles: &[&str]| -> Vec<SourcedEntry> {
        titles
            .iter()
            .map(|title| SourcedEntry {
                source: gid("apps"),
                score: 1000,
                ..entry(0, title, &[Slot::Primary])
            })
            .collect()
    };
    send(
        &port,
        SearchMessage::Results {
            source: ResultSource::Catalog,
            entries: hits::answered(catalog(&["mail", "maps"])),
        },
        vcx,
    );
    vcx.simulate_keystrokes("down");

    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Catalog,
            entries: hits::answered(catalog(&["calendar", "mail", "maps"])),
        },
        vcx,
    );

    assert_eq!(
        row_titles(&launcher, vcx),
        ["calendar", "mail", "maps", "alpha", "beta"]
    );
    launcher.read_with(vcx, |launcher, _| {
        assert_eq!(
            launcher
                .selected_entry()
                .map(|entry| entry.title)
                .as_deref(),
            Some("maps")
        );
    });
}

#[gpui::test]
fn a_refresh_that_only_brings_a_picture_does_not_hold_the_action_back(cx: &mut TestAppContext) {
    let port = Arc::new(HeldSearches::default());
    let (_launcher, vcx) = launcher_with_rows(&port, cx);
    let mut rows = entries(&[("alpha", &[Slot::Primary]), ("beta", &[Slot::Primary])]);
    rows[0].icon = Some(crate::test_support::mock_launcher::app_icon(
        std::path::Path::new("alpha.png"),
    ));

    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(rows),
        },
        vcx,
    );
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();

    assert_eq!(port.executed.load(std::sync::atomic::Ordering::SeqCst), 1);
}
