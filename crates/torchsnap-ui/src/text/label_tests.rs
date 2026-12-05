// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext, px};

use super::*;
use crate::test_support::laid_out_height;
use crate::theme::Colors;

#[test]
fn each_step_is_its_metrics_token() {
    let m = Metrics::standard();
    assert_eq!(TextStep::Micro.of(&m), m.text_micro);
    assert_eq!(TextStep::Caption.of(&m), m.text_caption);
    assert_eq!(TextStep::Xs.of(&m), m.text_xs);
    assert_eq!(TextStep::Control.of(&m), m.text_control);
    assert_eq!(TextStep::Sm.of(&m), m.text_sm);
    assert_eq!(TextStep::Base.of(&m), m.text_base);
    assert_eq!(TextStep::Lg.of(&m), m.text_lg);
    assert_eq!(TextStep::Title.of(&m), m.text_title);
    assert_eq!(TextStep::Display.of(&m), m.text_display);
}

#[test]
fn each_tone_is_its_palette_colour() {
    let p = Colors::light();
    assert_eq!(LabelTone::Primary.colour(&p), p.text_primary);
    assert_eq!(LabelTone::Secondary.colour(&p), p.text_secondary);
    assert_eq!(LabelTone::Tertiary.colour(&p), p.text_tertiary);
    assert_eq!(LabelTone::Muted.colour(&p), p.text_muted);
    assert_eq!(LabelTone::Accent.colour(&p), p.accent);
    assert_eq!(LabelTone::Error.colour(&p), p.error);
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
fn a_label_is_as_high_as_the_line_of_its_step(cx: &mut TestAppContext) {
    let m = Metrics::standard();
    for step in [TextStep::Xs, TextStep::Sm, TextStep::Title] {
        let height = laid_out_height(cx, move || {
            Label::new("label", "Hello").step(step).into_any_element()
        });
        assert_eq!(height, f32::from(step.of(&m).line_height), "{step:?}");
    }
}

#[gpui::test]
fn a_label_takes_layout_from_the_caller(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        Label::new("label", "Hello")
            .step(TextStep::Xs)
            .h(px(40.))
            .into_any_element()
    });
    assert_eq!(height, 40.0);
}
