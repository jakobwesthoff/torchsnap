// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{laid_out_width, paints_background};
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
    let others = [palette.text_secondary, palette.accent, palette.error];
    assert!(!others.contains(&palette.success));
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
