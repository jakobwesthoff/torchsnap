// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A launcher another program drives. Most tests open the launcher
//! through the registry, as the app does, and call what the control
//! channel calls.

use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext, WindowHandle};
use torchsnap_platform::fake::Fake;
use torchsnap_ui_kit::Slot;

use super::super::view::tests::{backend, entry, executed, open_launcher, type_query};
use super::*;
use crate::test_support::launcher::FakeLauncher;
use crate::test_support::views::ViewCall;

// =========================================================
// Fixtures
// =========================================================

struct Rig {
    port: Arc<FakeLauncher>,
    window: WindowHandle<Launcher>,
    _platform: Fake,
}

/// An open launcher over `port` after the search for `query`.
fn rig(port: Arc<FakeLauncher>, query: &str, cx: &mut TestAppContext) -> Rig {
    let (window, platform) = open_launcher(port.clone(), cx);
    let (launcher, cx) = view(window, cx);
    type_query(&launcher, query, cx);
    Rig {
        port,
        window,
        _platform: platform,
    }
}

fn view(
    window: WindowHandle<Launcher>,
    cx: &TestAppContext,
) -> (Entity<Launcher>, &'static mut VisualTestContext) {
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    (window.root(cx).expect("the window is open"), cx)
}

impl Rig {
    fn read<T>(&self, cx: &TestAppContext, read: impl FnOnce(&Launcher) -> T) -> T {
        self.window
            .read_with(cx, |launcher, _| read(launcher))
            .expect("the launcher is open")
    }
}

/// Two rows whose titles hold an "a".
fn two_rows() -> Arc<FakeLauncher> {
    backend(vec![
        entry(0, "alpha", &[Slot::Primary, Slot::Secondary]),
        entry(1, "beta", &[Slot::Primary]),
    ])
}

fn press(chord: &str, cx: &mut TestAppContext) -> Result<(), ControlError> {
    let pressed = cx.update(|cx| press_key(chord, cx));
    cx.run_until_parked();
    pressed
}

/// The reason `result` was refused for.
fn reason<T: std::fmt::Debug>(result: Result<T, ControlError>) -> String {
    let error = result.expect_err("it is refused");
    assert_eq!(error.code(), -1, "{error:?}");
    error.message().to_owned()
}

// =========================================================
// Pressing a key
// =========================================================

#[gpui::test]
fn a_letter_goes_into_the_search_field(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "alph", cx);

    press("a", cx).expect("presses");

    assert_eq!(rig.read(cx, |launcher| launcher.query.clone()), "alpha");
}

#[gpui::test]
fn an_arrow_moves_the_selection_and_return_runs_the_row(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "a", cx);

    press("down", cx).expect("presses");
    press("enter", cx).expect("presses");

    assert_eq!(executed(&rig.port), [("beta".to_owned(), Slot::Primary)]);
}

#[gpui::test]
fn a_chord_runs_the_slot_it_belongs_to(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "a", cx);

    press("cmd-enter", cx).expect("presses");

    assert_eq!(executed(&rig.port), [("alpha".to_owned(), Slot::Secondary)]);
}

#[gpui::test]
fn escape_on_an_empty_query_closes_the_launcher(cx: &mut TestAppContext) {
    let _rig = rig(two_rows(), "", cx);

    press("escape", cx).expect("presses");

    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_key_reaches_an_open_view(cx: &mut TestAppContext) {
    let port = FakeLauncher::default()
        .routing("things ", "test", "things")
        .opening_views();
    let rig = rig(Arc::new(port), "things ", cx);
    assert!(rig.read(cx, |launcher| launcher.view.is_some()));
    rig.port.calls();

    press("x", cx).expect("presses");

    let calls = rig.port.calls();
    assert!(
        calls.iter().any(|call| matches!(call, ViewCall::Send(..))),
        "{calls:?}"
    );
}

#[gpui::test]
fn return_presses_a_focused_button(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "", cx);
    rig.window
        .update(cx, |launcher, _, cx| {
            launcher.session.update(cx, |session, cx| {
                session.set_settings_recovery("/profile/settings.json.broken".into(), cx);
            });
        })
        .expect("the launcher is open");
    cx.run_until_parked();
    assert_eq!(rig.read(cx, |launcher| launcher.notices.len()), 1);

    // Tab walks from the field to the notice's buttons, the last of which
    // dismisses it.
    press("shift-tab", cx).expect("presses");
    press("enter", cx).expect("presses");

    assert_eq!(rig.read(cx, |launcher| launcher.notices.len()), 0);
}

#[gpui::test]
fn a_key_without_a_name_is_refused_and_types_nothing(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "a", cx);

    for chord in ["entr", "cmd-entr", "a-b", "cmd-", ""] {
        assert_eq!(reason(press(chord, cx)), "no key has this name", "{chord}");
    }

    assert_eq!(rig.read(cx, |launcher| launcher.query.clone()), "a");
    assert_eq!(executed(&rig.port), []);
}

#[gpui::test]
fn a_key_finds_no_launcher_that_is_hidden(cx: &mut TestAppContext) {
    let _rig = rig(two_rows(), "a", cx);
    cx.update(lifecycle::hide);

    assert_eq!(reason(press("enter", cx)), "the launcher is not open");
}

#[test]
fn every_kind_of_key_has_a_name() {
    for chord in [
        "a",
        "A",
        "ß",
        "1",
        "-",
        "cmd--",
        "space",
        "enter",
        "tab",
        "escape",
        "backspace",
        "f12",
        "pagedown",
        "shift-tab",
        "cmd-,",
        "secondary-enter",
    ] {
        assert!(keystroke(chord).is_some(), "{chord}");
    }
}
