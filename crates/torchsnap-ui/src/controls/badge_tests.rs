// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{laid_out_width, paints_background, paints_border};
use crate::test_support::{laid_out_height, probe};
use crate::theme::Colors;

#[gpui::test]
fn the_badge_takes_its_fixed_height_and_hugs_its_text(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || Badge::new("badge", "Bundled").into_any_element());
    assert_eq!(height, Badge::HEIGHT);
    let short = laid_out_width(cx, || Badge::new("badge", "Local"));
    let long = laid_out_width(cx, || Badge::new("badge", "Installed from a file"));
    assert!(short < long && long < 680.0);
}

#[test]
fn a_described_badge_is_a_label_with_the_explanation_as_description() {
    let badge = Badge::new("badge", "Bundled").described("Ships with the app.");
    assert_eq!(
        badge.accessible(),
        Some(Accessible::labelled(Role::Label, "Bundled").described("Ships with the app."))
    );
    assert_eq!(Badge::new("badge", "Bundled").accessible(), None);
}

#[test]
fn an_undescribed_badge_is_a_text_node_below_its_id() {
    let badge = Badge::new("badge-a", "Bundled");
    let other = Badge::new("badge-b", "Bundled");
    assert_ne!(badge.id, other.id);
    let node = badge.text_node();
    assert_eq!(
        node.id(),
        Some(&ElementId::from((ElementId::from("badge-a"), "text")))
    );
    assert_eq!(node.text().as_ref(), "Bundled");
}

#[test]
fn success_and_warning_have_their_own_text_colour() {
    let palette = Colors::light();
    assert_eq!(Tone::Success.colours(&palette).0, palette.success);
    assert_eq!(Tone::Warning.colours(&palette).0, palette.warning);
    let others = [
        palette.text_secondary,
        palette.accent_text,
        palette.danger_text,
    ];
    assert!(!others.contains(&palette.success));
}

/// An error badge reads in the error text colour on a tint and an outline
/// of the solid error colour, as every error fill takes it.
#[test]
fn an_error_badge_writes_in_the_error_text_on_a_tint_of_the_error_fill() {
    for palette in [Colors::light(), Colors::dark()] {
        assert_eq!(Tone::Error.hue(&palette), palette.danger);
        assert_eq!(
            Tone::Error.colours(&palette),
            (palette.danger_text, palette.danger.opacity(0.15))
        );
    }
}

/// An accent badge reads in the accent text colour on a tint and an
/// outline of the solid accent.
#[test]
fn an_accent_badge_writes_in_the_accent_text_on_a_tint_of_the_accent_fill() {
    for palette in [Colors::light(), Colors::dark()] {
        assert_eq!(Tone::Accent.hue(&palette), palette.accent);
        assert_eq!(
            Tone::Accent.colours(&palette),
            (palette.accent_text, palette.accent.opacity(0.15))
        );
    }
}

#[test]
fn the_other_tones_tint_in_their_text_colour() {
    let palette = Colors::light();
    for tone in [Tone::Neutral, Tone::Success, Tone::Warning] {
        let (text, tint) = tone.colours(&palette);
        assert_eq!(tone.hue(&palette), text, "{tone:?}");
        assert_eq!(tint, text.opacity(0.15), "{tone:?}");
    }
}

#[gpui::test]
fn each_tone_tints_the_badge_in_its_own_colour(cx: &mut TestAppContext) {
    for tone in [
        Tone::Neutral,
        Tone::Accent,
        Tone::Error,
        Tone::Success,
        Tone::Warning,
    ] {
        let (_, cx) = probe(cx, move || {
            Badge::new("badge", "Bundled").tone(tone).into_any_element()
        });
        let palette = cx.update(|_, cx| theme::palette(cx));
        let (_, tint) = tone.colours(&palette);
        assert!(paints_background(cx, tint), "{tone:?}");
    }
}

// =========================================================
// Outlined and compact looks
// =========================================================

#[gpui::test]
fn an_outlined_badge_takes_its_fixed_height_and_hugs_its_text(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        Badge::new("badge", "Network").outlined().into_any_element()
    });
    assert_eq!(height, Badge::HEIGHT);
    let short = laid_out_width(cx, || Badge::new("badge", "Files").outlined());
    let long = laid_out_width(cx, || Badge::new("badge", "Clipboard and files").outlined());
    assert!(short < long && long < 680.0);
}

#[gpui::test]
fn each_tone_outlines_an_outlined_badge_in_its_own_colour(cx: &mut TestAppContext) {
    for tone in [Tone::Neutral, Tone::Accent, Tone::Error] {
        let (_, cx) = probe(cx, move || {
            Badge::new("badge", "Network")
                .outlined()
                .tone(tone)
                .into_any_element()
        });
        let palette = cx.update(|_, cx| theme::palette(cx));
        let outline = match tone {
            Tone::Neutral => palette.border,
            _ => tone.hue(&palette).opacity(0.4),
        };
        assert!(paints_border(cx, outline), "{tone:?}");
    }
}

#[gpui::test]
fn a_tinted_badge_paints_no_outline(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || Badge::new("badge", "Local").into_any_element());
    let palette = cx.update(|_, cx| theme::palette(cx));
    assert!(!paints_border(cx, palette.border));
}

#[gpui::test]
fn a_compact_badge_is_its_text_line_high_and_smaller_than_an_outlined_one(cx: &mut TestAppContext) {
    let color = gpui::black();
    let height = laid_out_height(cx, move || {
        Badge::filled("badge", "New", color).into_any_element()
    });
    assert_eq!(height, 14.0);
    let compact = laid_out_width(cx, move || Badge::filled("badge", "Broad access", color));
    let outlined = laid_out_width(cx, || Badge::new("badge", "Broad access").outlined());
    assert!(compact < outlined, "{compact} is not below {outlined}");
}

#[gpui::test]
fn a_compact_badge_paints_no_outline_and_tints_in_its_colour(cx: &mut TestAppContext) {
    let color = Colors::light().warning;
    let (_, cx) = probe(cx, move || {
        Badge::filled("badge", "New", color).into_any_element()
    });
    let palette = cx.update(|_, cx| theme::palette(cx));
    assert!(!paints_border(cx, palette.border));
    assert!(paints_background(cx, color.opacity(0.15)));
}

#[test]
fn a_compact_badge_names_its_text_node_after_its_id() {
    let badge = Badge::filled("badge-f", "New", gpui::black());
    assert_eq!(
        badge.text_node().id(),
        Some(&ElementId::from((ElementId::from("badge-f"), "text")))
    );
}
