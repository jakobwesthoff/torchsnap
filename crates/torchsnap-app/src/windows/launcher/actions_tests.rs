// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;
use torchsnap_ui::keys::KeySystem;
use torchsnap_ui_kit::Slot;

use super::*;

#[test]
fn only_enter_is_bound_without_a_filled_slot() {
    let contexts: Vec<String> = ALL_SLOTS.map(slot_binding_context).into();
    assert_eq!(
        contexts,
        [
            "Launcher && !content_focus",
            "Launcher && slot_secondary",
            "Launcher && slot_copy",
            "Launcher && slot_reveal",
            "Launcher && slot_delete",
            "Launcher && slot_open_settings",
        ]
    );
}

#[gpui::test]
fn the_slot_keys_stay_out_of_the_keymap(cx: &mut TestAppContext) {
    let bound: Vec<&str> = cx
        .update(|cx| bindings(gpui::OperatingSystem::Mac, cx))
        .iter()
        .map(|binding| binding.action().name())
        .filter(|name| name.ends_with("::RunSlot"))
        .collect();
    assert!(bound.is_empty(), "{bound:?}");
}

#[test]
fn ctrl_d_and_ctrl_u_scroll_the_detail_on_every_system() {
    for os in [gpui::OperatingSystem::Mac, gpui::OperatingSystem::Linux] {
        let scrolls: Vec<(String, bool)> = keys()
            .bindings(os)
            .iter()
            .filter_map(|binding| {
                let scroll = binding.action().as_any().downcast_ref::<ScrollDetail>()?;
                let keystroke = binding.keystrokes()[0].inner().unparse(os);
                Some((keystroke, scroll.0))
            })
            .collect();
        assert_eq!(
            scrolls,
            [("ctrl-d".to_owned(), true), ("ctrl-u".to_owned(), false)],
            "{os:?}"
        );
    }
}

/// The key contexts from the window's root down to the focused element.
fn focus_path(contexts: &[&str]) -> Vec<gpui::KeyContext> {
    contexts
        .iter()
        .map(|context| gpui::KeyContext::parse(context).expect("the test names a valid context"))
        .collect()
}

fn keystroke(keys: &str) -> Keystroke {
    torchsnap_ui::keys::parse_keystroke(keys).expect("the test names a valid key")
}

#[gpui::test]
fn a_slot_key_matches_while_its_context_holds_on_the_focus_path(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(KeySystem(OperatingSystem::Mac)));
    let field = focus_path(&["Launcher slot_delete", "TextField"]);
    let slot =
        |keys: &str, cx: &mut TestAppContext| cx.update(|cx| slot_of(&keystroke(keys), &field, cx));
    assert_eq!(slot("cmd-backspace", cx), Some(Slot::Delete));
    assert_eq!(slot("enter", cx), Some(Slot::Primary));
    assert_eq!(slot("cmd-c", cx), None, "no copy slot");
    assert_eq!(slot("a", cx), None);
    assert_eq!(slot("backspace", cx), None);
}

#[gpui::test]
fn the_slot_keys_are_those_of_the_system_the_keys_are_bound_for(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(KeySystem(OperatingSystem::Linux)));
    let field = focus_path(&["Launcher slot_delete", "TextField"]);
    let slot =
        |keys: &str, cx: &mut TestAppContext| cx.update(|cx| slot_of(&keystroke(keys), &field, cx));
    assert_eq!(slot("ctrl-backspace", cx), Some(Slot::Delete));
    assert_eq!(slot("cmd-backspace", cx), None);
}

#[gpui::test]
fn return_is_no_slot_key_while_a_control_of_the_content_has_the_focus(cx: &mut TestAppContext) {
    let button = focus_path(&["Launcher slot_primary", "content_focus"]);
    assert_eq!(
        cx.update(|cx| slot_of(&keystroke("enter"), &button, cx)),
        None
    );
}
