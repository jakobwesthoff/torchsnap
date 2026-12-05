// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Switch` control: an on/off toggle.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Toggled, Window, div, prelude::*, px,
};

use crate::a11y::{Accessible, Role};
use crate::motion::{self, Tween};
use crate::theme;
use crate::traits::Disableable;

use super::interaction::{Handler, Ring, interactive};

/// How long the thumb takes to cross the track.
const SLIDE_DURATION: Duration = Duration::from_millis(150);

/// The thumb position to draw for a switch showing `checked`, and
/// whether the thumb still needs frames. `0.0` is the off end of the
/// track, `1.0` the on end. A toggle mid-slide turns around from where
/// the thumb was last drawn. A zero `slide` (Reduce motion) puts the thumb
/// at its end at once, also in the middle of a slide.
fn thumb_position(thumb: &mut Tween, checked: bool, slide: Duration, now: Instant) -> (f32, bool) {
    let end = if checked { 1.0 } else { 0.0 };
    if slide.is_zero() && thumb.is_running() {
        *thumb = Tween::new(end);
    }
    thumb.retarget(end, slide);
    let position = thumb.sample(now);
    (position, thumb.is_running())
}

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    accessible: Accessible,
    on_change: Option<ChangeHandler>,
}

impl Switch {
    pub const WIDTH: f32 = 44.0;
    const THUMB: f32 = 20.0;
    const INSET: f32 = 2.0;
    /// How far the thumb moves between the two ends of the track.
    const TRAVEL: f32 = Self::WIDTH - Self::THUMB - 2.0 * Self::INSET;
    /// Debug selector of the thumb, for tests that look up its bounds.
    pub const THUMB_SELECTOR: &str = "switch-thumb";

    /// A switch that is `checked` or not. It shows no text, so
    /// `aria_label` names it for assistive technology.
    pub fn new(
        id: impl Into<ElementId>,
        checked: bool,
        aria_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            checked,
            accessible: Accessible::labelled(Role::Switch, aria_label),
            on_change: None,
        }
    }

    /// Receives the value the switch asks for, the opposite of the one
    /// it shows. The caller decides whether to show it.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let height = crate::theme::metrics(cx).control_sm;
        let checked = self.checked;
        let thumb = window.use_keyed_state((self.id.clone(), "slide"), cx, |_, _| {
            Tween::new(if checked { 1.0 } else { 0.0 })
        });
        // The executor's clock is the one the fade and the window timers
        // use, so a test that advances it moves the thumb as well.
        let now = cx.background_executor().now();
        let slide = motion::duration(SLIDE_DURATION, cx);
        let (position, sliding) =
            thumb.update(cx, |thumb, _| thumb_position(thumb, checked, slide, now));
        if sliding {
            window.request_animation_frame();
        }
        let on_change = self.on_change;
        // A click or key press asks for the opposite of what the switch
        // shows; the caller owns the value and decides.
        let handler: Option<Handler> = on_change.map(|on_change| -> Handler {
            Rc::new(move |window, cx| on_change(&!checked, window, cx))
        });

        let thumb = div()
            .size(px(Self::THUMB))
            .ml(px(Self::TRAVEL * position))
            .flex_none()
            .rounded_full()
            .bg(palette.on_accent)
            .shadow_sm()
            .debug_selector(|| Self::THUMB_SELECTOR.into());
        // The off track shares the slider's track colour, which shows on the
        // surface of a settings row and of a card.
        let track = div()
            .id(self.id.clone())
            .flex()
            .items_center()
            .flex_none()
            .w(px(Self::WIDTH))
            .h(height)
            .px(px(Self::INSET))
            .rounded_full()
            .bg(if checked {
                palette.accent
            } else {
                palette.track
            })
            .child(thumb)
            .aria_toggled(Toggled::from(checked));
        let ring = Ring::kept((self.id, "focus"), f32::from(height) / 2., window, cx);
        interactive(track, self.accessible, handler, ring, cx)
    }
}

/// A disabled switch takes no focus and reports no change.
impl Disableable for Switch {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod tests;
