// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The look of every window: colours, metrics and fonts, light and dark.
//!
//! The colours are those of the React UI's theme (Tailwind's oklch values
//! converted to sRGB). The theme lives in a GPUI global that follows the OS
//! appearance. There is no theme setting. Each window root calls
//! [`Theme::sync`] when its window's appearance changes, and components
//! read [`Theme::of`] inside `render`. A host that wants other colours
//! installs its own [`ThemeSet`] with [`Theme::install`]; without one the
//! standard set applies.

pub mod colors;
pub mod metrics;

use gpui::{App, Div, Global, Styled, WindowAppearance, div};

pub use colors::Colors;
pub use metrics::{Metrics, TextSize};

/// The launcher's original name for [`Colors`].
pub type Palette = Colors;

/// The two looks. GPUI's vibrant window appearances fold into them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

impl From<WindowAppearance> for Appearance {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

/// The font families. Inter is the text face of every window and no system
/// font stands in (the faces are registered by [`crate::assets`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fonts {
    pub sans: &'static str,
    pub mono: &'static str,
}

/// The colours of both appearances. [`Theme::sync`] and [`Theme::force`]
/// pick the one that matches the appearance they are given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeSet {
    pub light: Colors,
    pub dark: Colors,
}

impl ThemeSet {
    /// The colours a theme has until a host installs its own.
    pub fn standard() -> Self {
        Self {
            light: Colors::light(),
            dark: Colors::dark(),
        }
    }

    fn colors(&self, appearance: Appearance) -> Colors {
        match appearance {
            Appearance::Light => self.light,
            Appearance::Dark => self.dark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub appearance: Appearance,
    pub colors: Colors,
    pub metrics: Metrics,
    pub fonts: Fonts,
    /// Whether the OS asks for reduced motion. Animated components skip
    /// their animation when it is set. The app copies the platform's
    /// answer in with [`Theme::set_reduce_motion`].
    pub reduce_motion: bool,
}

impl Theme {
    fn new(set: &ThemeSet, appearance: Appearance, reduce_motion: bool) -> Self {
        Self {
            appearance,
            colors: set.colors(appearance),
            metrics: Metrics::standard(),
            fonts: Fonts {
                sans: crate::assets::FONT_FAMILY,
                mono: crate::assets::MONO_FONT_FAMILY,
            },
            reduce_motion,
        }
    }

    /// The active theme, light until one is installed so that a window
    /// drawn before start-up (a test) still renders.
    pub fn of(cx: &App) -> Self {
        cx.try_global::<ThemeState>().map_or_else(
            || Self::new(&ThemeSet::standard(), Appearance::Light, false),
            |state| state.theme,
        )
    }

    /// Installs the theme of `appearance` and redraws every window, since a
    /// changed global notifies no view by itself. Returns whether the
    /// theme changed: a repeated appearance redraws nothing, and while the
    /// theme is forced nothing changes at all.
    pub fn sync(appearance: WindowAppearance, cx: &mut App) -> bool {
        let wanted = Appearance::from(appearance);
        let (reduce_motion, installed) = match cx.try_global::<ThemeState>() {
            Some(state) if state.forced => return false,
            Some(state) => (state.theme.reduce_motion, state.theme.appearance == wanted),
            None => (false, false),
        };
        if installed {
            return false;
        }
        let set = Self::installed_set(cx);
        cx.set_global(ThemeState {
            theme: Self::new(&set, wanted, reduce_motion),
            set,
            forced: false,
        });
        cx.refresh_windows();
        true
    }

    /// Installs `set` as the colours of both appearances. The theme is
    /// rebuilt at once from the appearance, `reduce_motion` and pin it has
    /// now, so the new colours show without another [`Theme::sync`]
    /// (which does nothing while the appearance is unchanged).
    pub fn install(set: ThemeSet, cx: &mut App) {
        let (appearance, reduce_motion, forced) = match cx.try_global::<ThemeState>() {
            Some(state) => (
                state.theme.appearance,
                state.theme.reduce_motion,
                state.forced,
            ),
            None => (Appearance::Light, false, false),
        };
        cx.set_global(ThemeState {
            theme: Self::new(&set, appearance, reduce_motion),
            set,
            forced,
        });
        cx.refresh_windows();
    }

    fn installed_set(cx: &App) -> ThemeSet {
        cx.try_global::<ThemeState>()
            .map_or_else(ThemeSet::standard, |state| state.set)
    }

    /// Records the OS's Reduce Motion setting and redraws when it changed.
    pub fn set_reduce_motion(reduce_motion: bool, cx: &mut App) {
        let mut state = cx.try_global::<ThemeState>().copied().unwrap_or_else(|| {
            let set = ThemeSet::standard();
            ThemeState {
                theme: Self::new(&set, Appearance::Light, false),
                set,
                forced: false,
            }
        });
        if state.theme.reduce_motion == reduce_motion && cx.has_global::<ThemeState>() {
            return;
        }
        state.theme.reduce_motion = reduce_motion;
        cx.set_global(state);
        cx.refresh_windows();
    }

    /// Pins the theme to `appearance` until the app ends. [`Theme::sync`]
    /// does nothing afterwards: the headless test window always reports
    /// Light and would undo the pin the moment its view syncs.
    #[cfg(any(test, feature = "test-support"))]
    pub fn force(appearance: WindowAppearance, cx: &mut App) {
        let reduce_motion = Self::of(cx).reduce_motion;
        let set = Self::installed_set(cx);
        cx.set_global(ThemeState {
            theme: Self::new(&set, Appearance::from(appearance), reduce_motion),
            set,
            forced: true,
        });
        cx.refresh_windows();
    }
}

#[derive(Clone, Copy)]
struct ThemeState {
    theme: Theme,
    /// What `theme` is built from, kept so a change of appearance can
    /// rebuild it.
    set: ThemeSet,
    forced: bool,
}

impl Global for ThemeState {}

/// Installs the theme of the system's appearance, the start step of this
/// module.
pub fn init(cx: &mut App) {
    Theme::sync(cx.window_appearance(), cx);
}

/// [`Theme::sync`] under the name the launcher windows call.
pub fn set_appearance(appearance: WindowAppearance, cx: &mut App) {
    Theme::sync(appearance, cx);
}

/// The colours of the active theme.
pub fn palette(cx: &App) -> Palette {
    Theme::of(cx).colors
}

/// The root element of a window: full size, the theme's text colour and
/// Inter as the text family every descendant inherits. A window sets its
/// background on the result when it has one. A root built from a bare
/// `div()` would draw its text in the system font, so every window root
/// starts here.
pub fn window_root(cx: &App) -> Div {
    let theme = Theme::of(cx);
    div()
        .size_full()
        .font_family(theme.fonts.sans)
        .text_color(theme.colors.text_primary)
}

#[cfg(test)]
mod tests {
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
            assert_eq!(palette(cx), Palette::dark());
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
            assert_eq!(text.color, Some(Theme::of(cx).colors.text_primary));
        });
    }
}
