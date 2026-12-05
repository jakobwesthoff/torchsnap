// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The info overlay of the launcher mascot (`src/mascot/MascotInfoOverlay.tsx`,
//! `src/launcher/hooks/useMascotInfo.ts` at `548d921b`): a double click on Snappy covers the card with the
//! variant's `alt` text for three seconds, then fades out. A click on the
//! overlay closes it, another double click restarts the three seconds.
//!
//! The overlay is a view the launcher places inside its card as the last
//! child, so it paints over the search row and everything below it. It
//! wraps the text over as many lines as it needs. It fades
//! unless the theme asks for reduced motion, which makes it appear and
//! disappear in one frame.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Context, ElementId, MouseButton, SharedString, Task, Text,
    Window, div, prelude::*, px,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::a11y_text;
use torchsnap_ui::theme::Theme;

/// How long the text stays after the last double click.
pub const VISIBLE_FOR: Duration = Duration::from_secs(3);
/// Length of the fade in and the fade out.
pub const FADE: Duration = Duration::from_millis(150);

/// Opacity of the card's surface colour behind the text.
const BACKDROP_OPACITY: f32 = 0.9;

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

    /// Shows `text` for [`VISIBLE_FOR`], starting the time again when it
    /// is already shown.
    pub fn show(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.phase = Phase::Shown;
        self.step += 1;
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(VISIBLE_FOR).await;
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
                cx.background_executor().timer(FADE).await;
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
            .rounded(px(16.))
            .bg(palette.surface.opacity(BACKDROP_OPACITY))
            // `text-sm`.
            .text_size(px(14.))
            .line_height(px(20.))
            .italic()
            .text_color(palette.text_secondary)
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
                Animation::new(FADE),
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
mod tests {
    use gpui::{Entity, TestAppContext};

    use super::*;

    fn overlay(reduce_motion: bool, cx: &mut TestAppContext) -> Entity<MascotInfoOverlay> {
        cx.update(|cx| {
            Theme::set_reduce_motion(reduce_motion, cx);
            cx.new(|_| MascotInfoOverlay::new())
        })
    }

    fn phase(overlay: &Entity<MascotInfoOverlay>, cx: &mut TestAppContext) -> Phase {
        overlay.read_with(cx, |overlay, _| overlay.phase())
    }

    fn show(overlay: &Entity<MascotInfoOverlay>, cx: &mut TestAppContext) {
        overlay.update(cx, |overlay, cx| overlay.show("Snappy waves.", cx));
    }

    #[gpui::test]
    fn the_text_stays_three_seconds_then_fades_for_a_short_while(cx: &mut TestAppContext) {
        let overlay = overlay(false, cx);
        show(&overlay, cx);
        assert_eq!(phase(&overlay, cx), Phase::Shown);

        cx.executor()
            .advance_clock(VISIBLE_FOR - Duration::from_millis(1));
        cx.run_until_parked();
        assert_eq!(phase(&overlay, cx), Phase::Shown);

        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert_eq!(phase(&overlay, cx), Phase::FadingOut);

        cx.executor().advance_clock(FADE);
        cx.run_until_parked();
        assert_eq!(phase(&overlay, cx), Phase::Hidden);
    }

    #[gpui::test]
    fn reduced_motion_hides_in_one_step(cx: &mut TestAppContext) {
        let overlay = overlay(true, cx);
        show(&overlay, cx);
        cx.executor().advance_clock(VISIBLE_FOR);
        cx.run_until_parked();
        assert_eq!(phase(&overlay, cx), Phase::Hidden);
    }

    #[gpui::test]
    fn showing_again_restarts_the_three_seconds(cx: &mut TestAppContext) {
        let overlay = overlay(false, cx);
        show(&overlay, cx);
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        show(&overlay, cx);
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert_eq!(
            phase(&overlay, cx),
            Phase::Shown,
            "4 s after the first show, 2 s after the second"
        );
    }

    #[gpui::test]
    fn hiding_by_hand_fades_out_and_ignores_a_hidden_overlay(cx: &mut TestAppContext) {
        let overlay = overlay(false, cx);
        overlay.update(cx, |overlay, cx| overlay.hide(cx));
        assert_eq!(phase(&overlay, cx), Phase::Hidden);
        show(&overlay, cx);
        overlay.update(cx, |overlay, cx| overlay.hide(cx));
        assert_eq!(phase(&overlay, cx), Phase::FadingOut);
        cx.executor().advance_clock(FADE);
        cx.run_until_parked();
        assert_eq!(phase(&overlay, cx), Phase::Hidden);
    }

    #[gpui::test]
    fn the_shown_text_is_a_node_keyed_by_the_step_of_the_overlay(cx: &mut TestAppContext) {
        let overlay = overlay(false, cx);
        show(&overlay, cx);
        let first = overlay.read_with(cx, |overlay, _| overlay.text_node());
        assert_eq!(first.text().as_ref(), "Snappy waves.");
        show(&overlay, cx);
        let second = overlay.read_with(cx, |overlay, _| overlay.text_node());
        assert_ne!(first.id(), second.id());
    }

    #[gpui::test]
    fn the_shown_text_is_announced_as_a_status(cx: &mut TestAppContext) {
        let overlay = overlay(false, cx);
        show(&overlay, cx);
        let accessible = overlay.read_with(cx, |overlay, _| overlay.accessible());
        assert_eq!(
            accessible,
            Accessible::labelled(Role::Status, "Snappy waves.")
        );
    }
}
