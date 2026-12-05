// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{TestAppContext, div};
use torchsnap_ui::test_support::laid_out_height;
use torchsnap_ui::theme::Metrics;

use super::*;

#[gpui::test]
fn a_page_title_is_a_level_one_heading_named_after_the_page(cx: &mut TestAppContext) {
    use gpui::{Element as _, Role, accesskit::Node};
    let title = cx.update(|cx| heading("page-title-General".into(), "General".into(), cx));
    assert_eq!(title.a11y_role(), Some(Role::Heading));
    let mut node = Node::new(Role::Heading);
    title.write_a11y_info(&mut node);
    assert_eq!(node.label(), Some("General"));
    assert_eq!(node.level(), Some(1));
}

fn block(height: f32) -> AnyElement {
    div().h(px(height)).into_any_element()
}

/// The height of the title, which is on a line of the title step.
fn title_height() -> f32 {
    f32::from(Metrics::standard().text_title.line_height)
}

#[gpui::test]
fn the_title_comes_first_and_the_content_follows_a_gap_apart(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        SettingsPage::new("page-title", "General")
            .child(block(40.))
            .child(block(30.))
            .into_any_element()
    });
    assert_eq!(height, title_height() + 16. + 40. + 16. + 30.);
}

#[gpui::test]
fn a_page_without_content_is_its_title_high(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        SettingsPage::new("page-title", "General").into_any_element()
    });
    assert_eq!(height, title_height());
}

#[gpui::test]
fn the_description_sits_under_the_title_4_points_below_it(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        SettingsPage::new("page-title", "General")
            .description(block(20.))
            .child(block(40.))
            .into_any_element()
    });
    assert_eq!(height, title_height() + 4. + 20. + 16. + 40.);
}
