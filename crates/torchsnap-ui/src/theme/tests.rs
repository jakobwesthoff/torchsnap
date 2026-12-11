// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;

#[gpui::test]
fn without_a_theme_installed_light_renders(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert_eq!(Theme::of(cx).appearance, Appearance::Light);
        assert_eq!(Theme::of(cx).colors, Colors::light());
        assert!(!Theme::of(cx).reduce_motion);
    });
}

#[gpui::test]
fn sync_installs_the_appearance_and_reports_a_change(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert!(Theme::sync(WindowAppearance::Dark, cx));
        assert_eq!(Theme::of(cx).colors, Colors::dark());
        assert!(Theme::sync(WindowAppearance::Light, cx));
        assert_eq!(Theme::of(cx).colors, Colors::light());
    });
}

#[gpui::test]
fn sync_with_the_same_appearance_changes_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert!(Theme::sync(WindowAppearance::Dark, cx));
        assert!(!Theme::sync(WindowAppearance::Dark, cx));
        // Vibrant dark is the same look.
        assert!(!Theme::sync(WindowAppearance::VibrantDark, cx));
    });
}

#[gpui::test]
fn sync_keeps_reduce_motion(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::sync(WindowAppearance::Light, cx);
        Theme::set_reduce_motion(true, cx);
        Theme::sync(WindowAppearance::Dark, cx);
        assert!(Theme::of(cx).reduce_motion);
    });
}

#[gpui::test]
fn reduce_motion_reaches_gpui_in_both_directions(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert!(!cx.reduce_motion());
        Theme::set_reduce_motion(true, cx);
        assert!(cx.reduce_motion());
        Theme::set_reduce_motion(false, cx);
        assert!(!cx.reduce_motion());
    });
}

#[gpui::test]
fn reduce_motion_reaches_gpui_when_the_theme_already_holds_the_value(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::set_reduce_motion(true, cx);
        // Something else cleared GPUI's flag; the theme still says true, and
        // setting the same value again must bring GPUI back in step.
        cx.set_reduce_motion(false);
        Theme::set_reduce_motion(true, cx);
        assert!(cx.reduce_motion());
    });
}

#[gpui::test]
fn reduce_motion_can_be_set_before_any_appearance(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::set_reduce_motion(true, cx);
        assert!(Theme::of(cx).reduce_motion);
        assert_eq!(Theme::of(cx).appearance, Appearance::Light);
        // The first sync still installs, and keeps the flag.
        assert!(Theme::sync(WindowAppearance::Dark, cx));
        assert!(Theme::of(cx).reduce_motion);
    });
}

#[gpui::test]
fn force_pins_the_theme_against_sync(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::force(WindowAppearance::Dark, cx);
        assert!(!Theme::sync(WindowAppearance::Light, cx));
        assert_eq!(Theme::of(cx).colors, Colors::dark());
        // A second force replaces the pin.
        Theme::force(WindowAppearance::Light, cx);
        assert_eq!(Theme::of(cx).colors, Colors::light());
    });
}

#[gpui::test]
fn force_keeps_reduce_motion(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::set_reduce_motion(true, cx);
        Theme::force(WindowAppearance::Dark, cx);
        assert!(Theme::of(cx).reduce_motion);
    });
}

/// Colours no appearance of the standard set has.
fn custom_set() -> ThemeSet {
    ThemeSet {
        light: Colors {
            accent: gpui::red(),
            ..Colors::light()
        },
        dark: Colors {
            accent: gpui::blue(),
            ..Colors::dark()
        },
    }
}

#[gpui::test]
fn an_installed_set_is_used_by_the_next_sync(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::install(custom_set(), cx);
        assert_eq!(palette(cx), custom_set().light);
        Theme::sync(WindowAppearance::Dark, cx);
        assert_eq!(palette(cx), custom_set().dark);
        Theme::sync(WindowAppearance::Light, cx);
        assert_eq!(palette(cx), custom_set().light);
    });
}

#[gpui::test]
fn installing_after_a_sync_takes_effect_without_another_sync(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::sync(WindowAppearance::Dark, cx);
        assert_eq!(palette(cx), Colors::dark());
        Theme::install(custom_set(), cx);
        assert_eq!(Theme::of(cx).appearance, Appearance::Dark);
        assert_eq!(palette(cx), custom_set().dark);
        // The appearance did not change, so a sync has nothing to do.
        assert!(!Theme::sync(WindowAppearance::Dark, cx));
        assert_eq!(palette(cx), custom_set().dark);
    });
}

#[gpui::test]
fn a_second_install_replaces_the_first_for_the_same_appearance(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::sync(WindowAppearance::Dark, cx);
        Theme::install(custom_set(), cx);
        Theme::install(ThemeSet::standard(), cx);
        assert_eq!(palette(cx), Colors::dark());
    });
}

#[gpui::test]
fn installing_keeps_reduce_motion(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::set_reduce_motion(true, cx);
        Theme::install(custom_set(), cx);
        assert!(Theme::of(cx).reduce_motion);
        Theme::set_reduce_motion(false, cx);
        assert_eq!(palette(cx), custom_set().light);
    });
}

#[gpui::test]
fn installing_while_forced_keeps_the_pin_and_takes_the_colours(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Theme::force(WindowAppearance::Dark, cx);
        Theme::install(custom_set(), cx);
        assert_eq!(palette(cx), custom_set().dark);
        assert!(!Theme::sync(WindowAppearance::Light, cx));
        assert_eq!(palette(cx), custom_set().dark);
        // A new force builds from the installed set too.
        Theme::force(WindowAppearance::Light, cx);
        assert_eq!(palette(cx), custom_set().light);
    });
}

#[test]
fn the_standard_set_is_the_two_standard_palettes() {
    let set = ThemeSet::standard();
    assert_eq!(set.light, Colors::light());
    assert_eq!(set.dark, Colors::dark());
}

#[gpui::test]
fn the_launcher_names_still_work(cx: &mut TestAppContext) {
    cx.update(|cx| {
        set_appearance(WindowAppearance::Dark, cx);
        assert_eq!(palette(cx), Colors::dark());
    });
}

#[test]
fn fonts_are_inter_and_the_mono_face_of_the_assets() {
    let fonts = Theme::new(&ThemeSet::standard(), Appearance::Light, false).fonts;
    assert_eq!(fonts.sans, "Inter");
    assert_eq!(fonts.mono, crate::assets::MONO_FONT_FAMILY);
}

#[gpui::test]
fn a_window_root_sets_inter_and_the_text_colour(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut root = window_root(cx);
        let text = &root.style().text;
        assert_eq!(
            text.font_family.as_ref().map(|family| family.as_ref()),
            Some("Inter")
        );
        assert_eq!(text.color, Some(Theme::of(cx).colors.text));
    });
}

/// Linux draws emoji with the shipped bitmap font, which every window
/// root names as a fallback after Inter. macOS names none.
#[gpui::test]
fn a_window_root_names_the_emoji_font_as_a_fallback_on_linux_only(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut root = window_root(cx);
        let fallbacks = root
            .style()
            .text
            .font_fallbacks
            .as_ref()
            .map(|fallbacks| fallbacks.fallback_list().to_vec());
        if cfg!(target_os = "linux") {
            assert_eq!(fallbacks, Some(vec!["Torchsnap Emoji".to_owned()]));
        } else {
            assert_eq!(fallbacks, None);
        }
    });
}
