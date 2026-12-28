// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The look of every window: colours, metrics and fonts, light and dark.
//!
//! The colours are steps of the Radix colour scales ([`radix`]), given
//! their jobs in [`colors`]. The theme lives in a GPUI global that follows the OS
//! appearance. There is no theme setting. Each window root calls
//! [`Theme::sync`] when its window's appearance changes, and components
//! read [`Theme::of`] inside `render`. A host that wants other colours
//! installs its own [`ThemeSet`] with [`Theme::install`]; without one the
//! standard set applies.

pub mod colors;
pub mod metrics;
pub mod radix;

use gpui::{App, Div, Global, Styled, WindowAppearance, div};

pub use colors::Colors;
pub use metrics::{IconStep, Metrics, TextMetrics};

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

/// The colours of both appearances. [`Theme::sync`] and `Theme::force`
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
    /// GPUI's own flag follows it, so `with_animation` and animated images
    /// stand still without a check of their own. The theme stays the one
    /// place the app writes the setting to.
    pub fn set_reduce_motion(reduce_motion: bool, cx: &mut App) {
        cx.set_reduce_motion(reduce_motion);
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

/// Installs the theme of the system's appearance, this module's step of the
/// start.
pub fn init(cx: &mut App) {
    Theme::sync(cx.window_appearance(), cx);
}

/// [`Theme::sync`] under the name the launcher windows call.
pub fn set_appearance(appearance: WindowAppearance, cx: &mut App) {
    Theme::sync(appearance, cx);
}

/// The colours of the active theme.
pub fn palette(cx: &App) -> Colors {
    Theme::of(cx).colors
}

/// The metrics of the active theme.
pub fn metrics(cx: &App) -> Metrics {
    Theme::of(cx).metrics
}

/// The root element of a window: full size, the theme's text colour and
/// Inter as the text family every descendant inherits. A window sets its
/// background on the result when it has one. A root built from a bare
/// `div()` would draw its text in the system font, so every window root
/// starts here.
pub fn window_root(cx: &App) -> Div {
    let theme = Theme::of(cx);
    let root = div()
        .size_full()
        .font_family(theme.fonts.sans)
        .text_color(theme.colors.text);
    with_emoji_fallback(root)
}

/// GPUI draws colour glyphs only from a font it can read, which Linux's
/// COLRv1 emoji fonts are not, so a window there falls back to the shipped
/// bitmap font after Inter.
#[cfg(target_os = "linux")]
fn with_emoji_fallback(mut root: Div) -> Div {
    root.text_style().font_fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![
        crate::assets::EMOJI_FONT_FAMILY.to_owned(),
    ]));
    root
}

#[cfg(not(target_os = "linux"))]
fn with_emoji_fallback(root: Div) -> Div {
    root
}

#[cfg(test)]
mod tests;
