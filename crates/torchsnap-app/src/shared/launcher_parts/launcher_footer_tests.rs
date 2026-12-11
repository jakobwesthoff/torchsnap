// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Modifiers, TestAppContext};
use torchsnap_ui_kit::Slot;

use super::*;
use crate::ports::launcher::Action;
use crate::shared::launcher_parts::slots::RunSlot;
use torchsnap_ui::test_support::{laid_out_height, probe};

fn state() -> FooterState {
    FooterState::for_entry(
        &[
            Action::labeled(Slot::Primary, "Open"),
            Action::unlabeled(Slot::Reveal),
        ],
        "Safari",
        gpui::OperatingSystem::Mac,
    )
}

#[gpui::test]
fn the_footer_has_its_fixed_height_in_every_form(cx: &mut TestAppContext) {
    let hints = laid_out_height(cx, || LauncherFooter::hints(state()).into_any_element());
    let error = laid_out_height(cx, || {
        LauncherFooter::error("Safari failed: no such file").into_any_element()
    });
    let warning = laid_out_height(cx, || {
        LauncherFooter::warning("Changed, press again").into_any_element()
    });
    assert_eq!(
        (hints, error, warning),
        (
            LauncherFooter::HEIGHT,
            LauncherFooter::HEIGHT,
            LauncherFooter::HEIGHT
        )
    );
}

#[gpui::test]
fn the_hints_of_an_entry_stand_under_the_footers_name(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || LauncherFooter::hints(state()).into_any_element());
    assert!(cx.debug_bounds("launcher-footer").is_some());
    assert!(cx.debug_bounds("launcher-footer-primary").is_some());
    assert!(cx.debug_bounds("launcher-footer-0").is_some());
    assert!(cx.debug_bounds("launcher-footer-1").is_none());
}

/// Six hints whose labels together are far wider than the footer.
fn long_hints() -> FooterState {
    let long = |slot| {
        Action::labeled(
            slot,
            "Open the selected document in the editor that was used last",
        )
    };
    FooterState::for_entry(
        &[
            long(Slot::Primary),
            long(Slot::Secondary),
            long(Slot::Copy),
            long(Slot::Reveal),
            long(Slot::Delete),
            long(Slot::OpenSettings),
        ],
        "Document",
        gpui::OperatingSystem::Mac,
    )
}

#[gpui::test]
fn six_long_hints_stay_on_one_line_and_end_in_a_more_hint(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        LauncherFooter::hints(long_hints()).into_any_element()
    });
    assert_eq!(height, LauncherFooter::HEIGHT);
    let (_, cx) = probe(cx, || {
        LauncherFooter::hints(long_hints()).into_any_element()
    });
    assert!(cx.debug_bounds("launcher-footer-more").is_some());
}

#[gpui::test]
fn a_click_on_the_row_of_a_hidden_hint_runs_its_slot(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        LauncherFooter::hints(long_hints()).into_any_element()
    });
    let ran = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let record = ran.clone();
    cx.update(|_, cx| {
        cx.on_action(move |run: &RunSlot, _| record.borrow_mut().push(run.0));
    });
    let more = cx
        .debug_bounds("launcher-footer-more")
        .expect("the footer has a more hint");
    cx.simulate_mouse_move(more.center(), None, Modifiers::none());
    let last_row = (0..5)
        .rev()
        .find_map(|index| {
            let name: &'static str = Box::leak(format!("launcher-footer-hidden-{index}").into());
            cx.debug_bounds(name)
        })
        .expect("the list has rows");
    cx.simulate_click(last_row.center(), Modifiers::none());
    assert_eq!(
        *ran.borrow(),
        [Slot::OpenSettings],
        "the last hint is the last row"
    );
}
