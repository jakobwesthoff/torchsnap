// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;
use torchsnap_ui::test_support::quads::{painted_quads, paints_border};
use torchsnap_ui::test_support::{laid_out_height, probe};

use super::*;

#[gpui::test]
fn the_notice_has_its_fixed_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        LauncherNotice::new("Clipboard failed to start").into_any_element()
    });
    assert_eq!(height, LauncherNotice::height());
}

#[gpui::test]
fn a_busy_notice_has_its_fixed_height_too(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        LauncherNotice::new("Retrying...").busy().into_any_element()
    });
    assert_eq!(height, LauncherNotice::height());
}

#[test]
fn the_line_is_an_alert_named_by_the_whole_message() {
    use gpui::{Element as _, accesskit::Node};
    let line = line("save-failure-notice", 0, false, "Could not save".into());
    assert_eq!(line.a11y_role(), Some(Role::Alert));
    let mut node = Node::new(Role::Alert);
    line.write_a11y_info(&mut node);
    assert_eq!(node.label(), Some("Could not save"));
}

#[test]
fn the_line_of_a_busy_notice_is_a_status() {
    use gpui::Element as _;
    let line = line("save-failure-notice", 0, true, "Retrying...".into());
    assert_eq!(line.a11y_role(), Some(Role::Status));
}

#[test]
fn each_announcement_is_a_line_of_its_own() {
    use gpui::Element;
    let first = line("save-failure-notice", 0, false, "Could not save".into());
    let again = line("save-failure-notice", 1, false, "Could not save".into());
    assert_ne!(Element::id(&first), Element::id(&again));
}

/// A border on the notice runs square along the card's rounded bottom edge
/// when no results follow it, and GPUI does not clip it to the corners. The
/// divider to the results is the results panel's own line.
#[gpui::test]
fn the_notice_paints_no_border_of_its_own(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        LauncherNotice::new("Clipboard failed to start").into_any_element()
    });
    let borders = cx.update(|window, _| {
        painted_quads(window)
            .iter()
            .filter(|quad| paints_border(quad))
            .count()
    });
    assert_eq!(borders, 0);
}
