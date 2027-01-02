// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::OperatingSystem::Mac;
use gpui::{AnyElement, IntoElement, Modifiers, TestAppContext};

use super::*;
use torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR;
use torchsnap_ui::test_support::scrollbars::SystemScrollbars;
use torchsnap_ui::test_support::{laid_out_height, probe};

fn state() -> FooterState {
    FooterState::for_entry(
        &[
            Action::labeled(Slot::Primary, "Open"),
            Action::unlabeled(Slot::Reveal),
        ],
        "Safari",
        Mac,
    )
}

fn hints_bar(state: FooterState) -> AnyElement {
    state.bar().expect("the state has hints").into_any_element()
}

#[gpui::test]
fn the_footer_has_its_fixed_height_in_every_form(cx: &mut TestAppContext) {
    let hints = laid_out_height(cx, || hints_bar(state()));
    let error = laid_out_height(cx, || {
        FooterLine::Error("Safari: Could not open the application: no such file".into())
            .bar()
            .into_any_element()
    });
    let warning = laid_out_height(cx, || {
        FooterLine::Warning("Changed, press again".into())
            .bar()
            .into_any_element()
    });
    assert_eq!(
        (hints, error, warning),
        (HintBar::HEIGHT, HintBar::HEIGHT, HintBar::HEIGHT)
    );
}

#[gpui::test]
fn the_hints_of_an_entry_stand_under_the_footers_name(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || hints_bar(state()));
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
        Mac,
    )
}

#[gpui::test]
fn six_long_hints_stay_on_one_line_and_end_in_a_more_hint(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || hints_bar(long_hints()));
    assert_eq!(height, HintBar::HEIGHT);
    let (_, cx) = probe(cx, || hints_bar(long_hints()));
    assert!(cx.debug_bounds("launcher-footer-more").is_some());
}

#[gpui::test]
fn a_click_on_the_row_of_a_hidden_hint_runs_its_slot(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || hints_bar(long_hints()));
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

/// The scrollbars of the launcher show under the pointer only, also on a
/// system that always shows them (ADR 139).
#[gpui::test]
fn the_list_of_hidden_hints_shows_no_scrollbar_at_rest(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(false);
    let mut state = long_hints();
    state.hints = state.hints.iter().cycle().take(60).cloned().collect();
    let (_, cx) = probe(cx, move || hints_bar(state.clone()));
    let more = cx
        .debug_bounds("launcher-footer-more")
        .expect("the footer has a more hint");

    cx.simulate_mouse_move(more.center(), None, Modifiers::none());
    // The bar is drawn a frame after the one that measured the content.
    for _ in 0..2 {
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }

    let list = cx
        .debug_bounds("popover-content")
        .expect("the list is open");
    let last = cx
        .debug_bounds("launcher-footer-hidden-50")
        .expect("the list holds the row");
    assert!(last.bottom() > list.bottom(), "the list scrolls");
    assert!(cx.debug_bounds(THUMB_SELECTOR).is_none());
}

#[test]
fn footer_puts_primary_left_and_keeps_host_order_on_the_right() {
    let actions = [
        Action::unlabeled(Slot::Copy),
        Action::labeled(Slot::Secondary, "Reveal in Finder"),
        Action::labeled(Slot::Primary, "Open"),
    ];
    let footer = FooterState::for_entry(&actions, "Safari", Mac);
    assert_eq!(
        footer.primary.as_ref().map(|hint| hint.label.as_ref()),
        Some("Open")
    );
    let labels: Vec<_> = footer
        .hints
        .iter()
        .map(|hint| hint.label.as_ref())
        .collect();
    assert_eq!(labels, ["Copy", "Reveal in Finder"]);
    assert!(footer.bar().is_some());
}

#[test]
fn footer_without_actions_is_empty() {
    assert!(FooterState::for_entry(&[], "x", Mac).bar().is_none());
    let only_hint = FooterState::for_entry(&[Action::unlabeled(Slot::Copy)], "x", Mac);
    assert!(only_hint.primary.is_none());
    assert!(only_hint.bar().is_some());
}

#[test]
fn every_hint_of_an_entry_runs_its_slot_on_a_click() {
    let actions = [
        Action::labeled(Slot::Primary, "Open"),
        Action::unlabeled(Slot::Copy),
        Action::unlabeled(Slot::Delete),
    ];
    let footer = FooterState::for_entry(&actions, "Safari", Mac);
    assert_eq!(
        footer.primary.expect("a primary hint").action,
        Some(HintAction::new(RunSlot(Slot::Primary)))
    );
    let runs: Vec<_> = footer
        .hints
        .iter()
        .map(|hint| hint.action.clone())
        .collect();
    assert_eq!(
        runs,
        [
            Some(HintAction::new(RunSlot(Slot::Copy))),
            Some(HintAction::new(RunSlot(Slot::Delete)))
        ]
    );
}
