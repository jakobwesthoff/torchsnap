// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The info overlay of the launcher mascot (`src/mascot/MascotInfoOverlay.tsx`,
//! `src/launcher/hooks/useMascotInfo.ts` at `7181e771`): a double click on Snappy covers the card with the
//! variant's `alt` text for three seconds, then fades out. A click on the
//! overlay closes it, another double click restarts the three seconds.
//!
//! The overlay is a view the launcher places inside its card as the last
//! child, so it paints over the search row and everything below it. It
//! wraps the text over as many lines as it needs. It fades
//! unless the theme asks for reduced motion, which makes it appear and
//! disappear in one frame.

use std::time::Duration;
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    Animation, AnimationExt as _, Context, ElementId, Hsla, MouseButton, SharedString, Task, Text,
    Window, div, prelude::*, px,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::a11y_text;
use torchsnap_ui::theme::{Colors, Theme};

/// How long the text stays after the last double click.
pub const VISIBLE_DURATION: Duration = Duration::from_secs(3);
/// Length of the fade in and the fade out.
pub const FADE_DURATION: Duration = Duration::from_millis(150);

/// The colour that covers the card while the text shows. It is the plain
/// surface colour: any transparency lets the search field's placeholder and
/// caret read through the first line.
fn backdrop(surface: Hsla) -> Hsla {
    surface
}

/// The colour of the shown text.
fn text_colour(colors: &Colors) -> Hsla {
    colors.text
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Hidden,
    /// Fading in, then holding.
    Shown,
    FadingOut,
}

pub struct MascotInfoOverlay {
    phase: Phase,
    text: SharedString,
    /// Distinguishes the animations of successive phases, which GPUI
    /// would otherwise not restart.
    step: u64,
    /// The timer of the current phase. Replacing it cancels the older one.
    timer: Option<Task<()>>,
}

impl MascotInfoOverlay {
    pub fn new() -> Self {
        Self {
            phase: Phase::Hidden,
            text: SharedString::default(),
            step: 0,
            timer: None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Shows `text` for [`VISIBLE_DURATION`], starting the time again when it
    /// is already shown.
    pub fn show(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.phase = Phase::Shown;
        self.step += 1;
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(VISIBLE_DURATION).await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |overlay, cx| overlay.hide(cx)),
            );
        }));
        cx.notify();
    }

    /// Starts the fade out, or hides at once under reduced motion.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Shown {
            return;
        }
        self.step += 1;
        if Theme::of(cx).reduce_motion {
            self.phase = Phase::Hidden;
            self.timer = None;
        } else {
            self.phase = Phase::FadingOut;
            self.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FADE_DURATION).await;
                torchsnap_ui::released::ignore_released(this.update(cx, |overlay, cx| {
                    overlay.phase = Phase::Hidden;
                    cx.notify();
                }));
            }));
        }
        cx.notify();
    }
}

impl MascotInfoOverlay {
    /// The shown text as a node for assistive technology. Each step has its
    /// own overlay id, and the text is keyed by it, so a restarted overlay
    /// never repeats the id of the one before.
    fn text_node(&self) -> Text {
        a11y_text::text(
            &ElementId::from(("mascot-info", self.step)),
            "text",
            self.text.clone(),
        )
    }
}

impl MascotInfoOverlay {
    /// The overlay announces its text when it appears, as a status.
    fn accessible(&self) -> Accessible {
        Accessible::labelled(Role::Status, self.text.clone())
    }
}

impl Default for MascotInfoOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for MascotInfoOverlay {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx);
        let palette = theme.colors;
        let fading_out = self.phase == Phase::FadingOut;
        let overlay = self
            .accessible()
            .apply(div().id(("mascot-info", self.step)))
            .debug_selector(|| "mascot-info".into())
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .px(px(32.))
            // The card's corners; its clip is a rectangle.
            .rounded(torchsnap_ui::theme::metrics(cx).radius_2xl)
            .bg(backdrop(palette.surface))
            // `text-sm`.
            .text_scale(TextSize::Base, &torchsnap_ui::theme::metrics(cx))
            .italic()
            .text_color(text_colour(&palette))
            // The overlay swallows presses, so a click on it never
            // reaches the click-outside handler behind the card.
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_press))
            // A text that is a flex item keeps its one-line width and runs
            // past the card; the full-width block gives it a width to wrap
            // at.
            .child(
                div()
                    .debug_selector(|| "mascot-info-text".into())
                    .w_full()
                    .text_center()
                    .child(self.text_node()),
            );

        if self.phase == Phase::Hidden {
            return div().hidden().into_any_element();
        }
        if theme.reduce_motion {
            return overlay.into_any_element();
        }
        overlay
            .with_animation(
                ("mascot-info-fade", self.step),
                Animation::new(FADE_DURATION),
                move |element, progress| {
                    element.opacity(if fading_out { 1.0 - progress } else { progress })
                },
            )
            .into_any_element()
    }
}

impl MascotInfoOverlay {
    fn on_press(&mut self, _: &gpui::MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.hide(cx);
    }
}

#[cfg(test)]
#[path = "mascot_info_overlay_tests.rs"]
mod tests;
