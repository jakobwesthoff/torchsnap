// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;
use torchsnap_ui_kit::Slot;

use super::*;
use crate::ports::launcher::Action;
use torchsnap_ui::test_support::{laid_out_height, probe};

fn state() -> FooterState {
    FooterState::for_entry(
        &[
            Action::labeled(Slot::Primary, "Open"),
            Action::unlabeled(Slot::Reveal),
        ],
        "Safari",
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
