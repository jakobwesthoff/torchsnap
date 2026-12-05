// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{laid_out_width, paints_background, paints_border};
use crate::primitive::style;
use crate::test_support::both_themes;
use crate::test_support::{laid_out_height, probe};
use crate::theme::{Theme, radix};
use torchsnap_ui_kit::tokens::Step;

#[gpui::test]
fn the_badge_takes_its_fixed_height_and_hugs_its_text(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || Badge::new("badge", "Bundled").into_any_element());
    assert_eq!(
        height,
        f32::from(crate::theme::Metrics::standard().badge_height)
    );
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

/// What the retired `Tone` of a badge drew, as the scale that replaced it:
/// its text colour and the hue its tint and outline are made of, in both
/// appearances. Success and, in the dark theme, warning write in their
/// hue; an accent and an error write in step 11 of theirs on a tint of
/// step 9.
#[test]
fn the_scales_that_replaced_the_badge_tones_draw_what_the_tones_drew() {
    for theme in both_themes() {
        let p = theme.colors;
        let table = [
            (
                "Neutral",
                Scale::Neutral,
                p.text_secondary,
                p.text_secondary,
            ),
            ("Accent", Scale::Accent, p.accent_text, p.accent),
            ("Error", Scale::Danger, p.danger_text, p.danger),
            ("Success", Scale::Success, p.success, p.success),
        ];
        for (tone, scale, text, hue) in table {
            assert_eq!(colours(scale, &theme), (text, hue.opacity(0.15)), "{tone}");
        }
    }
}

/// Amber step 9 is a fill, so the light theme writes a warning in step 11
/// on a 28 % tint of step 9. The dark theme keeps step 9 on 15 %.
#[test]
fn a_warning_badge_writes_in_amber_11_on_a_stronger_tint_in_light_only() {
    let [light, dark] = both_themes();
    assert_eq!(
        colours(Scale::Warning, &light),
        (
            radix::WARNING.step(11, false),
            radix::WARNING.step(9, false).opacity(0.28)
        )
    );
    assert_eq!(
        colours(Scale::Warning, &dark),
        (dark.colors.warning, dark.colors.warning.opacity(0.15))
    );
}

#[test]
fn a_compact_badge_takes_the_warning_colours_of_a_tinted_one() {
    for theme in both_themes() {
        assert_eq!(
            compact_colours(Scale::Warning, &theme),
            colours(Scale::Warning, &theme)
        );
    }
}

/// The compact look tints in its text colour, so a scale other than
/// warning keeps what its callers drew before the look took a scale.
#[test]
fn a_compact_badge_of_another_scale_tints_in_its_text_colour() {
    for theme in both_themes() {
        for scale in [Scale::Accent, Scale::Danger, Scale::Success] {
            let text = colours(scale, &theme).0;
            assert_eq!(
                compact_colours(scale, &theme),
                (text, text.opacity(0.15)),
                "{scale:?}"
            );
        }
    }
}

#[test]
fn an_info_badge_reads_like_an_accent_one_in_its_own_scale() {
    for theme in both_themes() {
        let (text, hue) = style::ink(Scale::Info);
        assert_eq!(text, Color::Info(Step::of(11)));
        assert_eq!(hue, Color::Info(Step::of(9)));
        assert_eq!(colours(Scale::Info, &theme).0, style::colour(text, &theme));
    }
}

#[test]
fn only_a_neutral_badge_is_outlined_in_the_border_colour() {
    for theme in both_themes() {
        assert_eq!(outline(Scale::Neutral, &theme), theme.colors.border);
        assert_eq!(
            outline(Scale::Danger, &theme),
            theme.colors.danger.opacity(0.4)
        );
        assert_eq!(
            outline(Scale::Success, &theme),
            theme.colors.success.opacity(0.4)
        );
    }
}

#[gpui::test]
fn each_scale_tints_the_badge_in_its_own_colour(cx: &mut TestAppContext) {
    for scale in [
        Scale::Neutral,
        Scale::Accent,
        Scale::Danger,
        Scale::Success,
        Scale::Warning,
    ] {
        let (_, cx) = probe(cx, move || {
            Badge::new("badge", "Bundled")
                .scale(scale)
                .into_any_element()
        });
        let theme = cx.update(|_, cx| Theme::of(cx));
        let (_, tint) = colours(scale, &theme);
        assert!(paints_background(cx, tint), "{scale:?}");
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
    assert_eq!(
        height,
        f32::from(crate::theme::Metrics::standard().badge_height)
    );
    let short = laid_out_width(cx, || Badge::new("badge", "Files").outlined());
    let long = laid_out_width(cx, || Badge::new("badge", "Clipboard and files").outlined());
    assert!(short < long && long < 680.0);
}

#[gpui::test]
fn each_scale_outlines_an_outlined_badge_in_its_own_colour(cx: &mut TestAppContext) {
    for scale in [Scale::Neutral, Scale::Accent, Scale::Danger] {
        let (_, cx) = probe(cx, move || {
            Badge::new("badge", "Network")
                .outlined()
                .scale(scale)
                .into_any_element()
        });
        let theme = cx.update(|_, cx| Theme::of(cx));
        assert!(paints_border(cx, outline(scale, &theme)), "{scale:?}");
    }
}

#[gpui::test]
fn a_tinted_badge_paints_no_outline(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || Badge::new("badge", "Local").into_any_element());
    let palette = cx.update(|_, cx| Theme::of(cx).colors);
    assert!(!paints_border(cx, palette.border));
}

#[gpui::test]
fn a_compact_badge_is_its_text_line_high_and_smaller_than_an_outlined_one(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        Badge::filled("badge", "New", Scale::Neutral).into_any_element()
    });
    assert_eq!(height, 14.0);
    let compact = laid_out_width(cx, || {
        Badge::filled("badge", "Broad access", Scale::Neutral)
    });
    let outlined = laid_out_width(cx, || Badge::new("badge", "Broad access").outlined());
    assert!(compact < outlined, "{compact} is not below {outlined}");
}

#[gpui::test]
fn a_compact_badge_paints_no_outline_and_tints_in_the_colours_of_its_scale(
    cx: &mut TestAppContext,
) {
    for scale in [Scale::Warning, Scale::Accent] {
        let (_, cx) = probe(cx, move || {
            Badge::filled("badge", "New", scale).into_any_element()
        });
        let theme = cx.update(|_, cx| Theme::of(cx));
        assert!(!paints_border(cx, theme.colors.border));
        assert!(
            paints_background(cx, compact_colours(scale, &theme).1),
            "{scale:?}"
        );
    }
}

#[test]
fn a_compact_badge_names_its_text_node_after_its_id() {
    let badge = Badge::filled("badge-f", "New", Scale::Neutral);
    assert_eq!(
        badge.text_node().id(),
        Some(&ElementId::from((ElementId::from("badge-f"), "text")))
    );
}
