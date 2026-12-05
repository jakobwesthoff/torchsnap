// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext, px};

use super::*;
use crate::primitive::style;
use crate::test_support::{both_themes, laid_out_height};
use torchsnap_ui_kit::tokens::Step;

#[test]
fn each_size_is_its_metrics_token() {
    let m = Metrics::standard();
    assert_eq!(m.text(TextSize::TwoXs), m.text_2xs);
    assert_eq!(m.text(TextSize::Xs), m.text_xs);
    assert_eq!(m.text(TextSize::Sm), m.text_sm);
    assert_eq!(m.text(TextSize::Md), m.text_md);
    assert_eq!(m.text(TextSize::Base), m.text_base);
    assert_eq!(m.text(TextSize::Lg), m.text_lg);
    assert_eq!(m.text(TextSize::Xl), m.text_xl);
    assert_eq!(m.text(TextSize::TwoXl), m.text_2xl);
    assert_eq!(m.text(TextSize::ThreeXl), m.text_3xl);
}

/// What the retired `LabelTone` drew, as the wire colour that replaced it.
/// Every row resolves to the colour the tone had in both appearances.
#[test]
fn the_colours_that_replaced_the_label_tones_draw_what_they_drew() {
    for theme in both_themes() {
        let p = theme.colors;
        let table = [
            ("Primary", Color::Text, p.text),
            ("Secondary", Color::TextSecondary, p.text_secondary),
            ("Muted", Color::TextMuted, p.text_muted),
            ("Accent", Color::Accent(Step::of(11)), p.accent_text),
            ("Error", Color::Danger(Step::of(11)), p.danger_text),
        ];
        for (tone, color, drawn) in table {
            assert_eq!(style::colour(color, &theme), drawn, "{tone}");
        }
    }
}

#[test]
fn a_label_is_in_the_text_colour_unless_told_otherwise() {
    let label = Label::new("note", "Hello");
    assert_eq!(label.color, Color::Text);
    assert_eq!(label.color(Color::TextMuted).color, Color::TextMuted);
}

#[test]
fn a_label_is_named_after_its_owner_and_part() {
    let owner = ElementId::from("gadget-row");
    let by_id = Label::new("note", "Hello");
    assert_eq!(by_id.id, ElementId::from((ElementId::from("note"), "text")));
    let by_part = Label::part(&owner, "title", "Hello");
    assert_eq!(by_part.id, ElementId::from((owner, "title")));
}

#[gpui::test]
fn a_label_is_as_high_as_the_line_of_its_size(cx: &mut TestAppContext) {
    let m = Metrics::standard();
    for size in [TextSize::Sm, TextSize::Base, TextSize::TwoXl] {
        let height = laid_out_height(cx, move || {
            Label::new("label", "Hello").size(size).into_any_element()
        });
        assert_eq!(height, f32::from(m.text(size).line_height), "{size:?}");
    }
}

#[gpui::test]
fn a_label_takes_layout_from_the_caller(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        Label::new("label", "Hello")
            .size(TextSize::Sm)
            .h(px(40.))
            .into_any_element()
    });
    assert_eq!(height, 40.0);
}
