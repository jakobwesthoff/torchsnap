// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{laid_out_width, paints_border};
use crate::test_support::{laid_out_height, probe};

#[gpui::test]
fn the_tag_takes_its_fixed_height_and_hugs_its_text(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || Tag::new("tag", "Network").into_any_element());
    assert_eq!(height, Tag::HEIGHT);
    let short = laid_out_width(cx, || Tag::new("tag", "Files"));
    let long = laid_out_width(cx, || Tag::new("tag", "Clipboard and files"));
    assert!(short < long && long < 680.0);
}

#[test]
fn tags_with_different_ids_get_different_text_ids() {
    let a = Tag::new("tag-a", "Network");
    let b = Tag::new("tag-b", "Network");
    let (a, b) = (a.text_node(), b.text_node());
    assert_ne!(a.id(), b.id());
    assert_eq!(
        a.id(),
        Some(&ElementId::from((ElementId::from("tag-a"), "text")))
    );
    assert_eq!(a.text().as_ref(), "Network");
}

#[gpui::test]
fn a_filled_tag_is_its_text_line_high_and_smaller_than_the_outlined_tag(cx: &mut TestAppContext) {
    let color = gpui::black();
    let height = laid_out_height(cx, move || {
        Tag::filled("tag", "New", color).into_any_element()
    });
    assert_eq!(height, 14.0);
    let filled = laid_out_width(cx, move || Tag::filled("tag", "Broad access", color));
    let outlined = laid_out_width(cx, || Tag::new("tag", "Broad access"));
    assert!(filled < outlined, "{filled} is not below {outlined}");
}

#[gpui::test]
fn a_filled_tag_paints_no_outline(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        Tag::filled("tag", "New", gpui::black()).into_any_element()
    });
    let palette = cx.update(|_, cx| theme::palette(cx));
    assert!(!paints_border(cx, palette.border));
}

#[test]
fn a_filled_tag_names_its_text_node_after_its_id_like_any_tag() {
    let tag = Tag::filled("tag-f", "New", gpui::black());
    assert_eq!(
        tag.text_node().id(),
        Some(&ElementId::from((ElementId::from("tag-f"), "text")))
    );
}

#[gpui::test]
fn each_tone_outlines_the_tag_in_its_own_colour(cx: &mut TestAppContext) {
    for tone in [Tone::Neutral, Tone::Accent, Tone::Error] {
        let (_, cx) = probe(cx, move || {
            Tag::new("tag", "Network").tone(tone).into_any_element()
        });
        let palette = cx.update(|_, cx| theme::palette(cx));
        let (text, _) = tone.colours(&palette);
        let outline = match tone {
            Tone::Neutral => palette.border,
            _ => text.opacity(0.4),
        };
        assert!(paints_border(cx, outline), "{tone:?}");
    }
}
