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
const SLIDE: Duration = Duration::from_millis(150);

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
    pub const HEIGHT: f32 = 24.0;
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
        let checked = self.checked;
        let thumb = window.use_keyed_state((self.id.clone(), "slide"), cx, |_, _| {
            Tween::new(if checked { 1.0 } else { 0.0 })
        });
        // The executor's clock is the one the fade and the window timers
        // use, so a test that advances it moves the thumb as well.
        let now = cx.background_executor().now();
        let slide = motion::duration(SLIDE, cx);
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
        // The off track needs a tone that shows on the surface of a
        // settings row and of a card.
        let track = div()
            .id(self.id.clone())
            .flex()
            .items_center()
            .flex_none()
            .w(px(Self::WIDTH))
            .h(px(Self::HEIGHT))
            .px(px(Self::INSET))
            .rounded_full()
            .bg(if checked {
                palette.accent
            } else {
                palette.surface_active
            })
            .child(thumb)
            .aria_toggled(Toggled::from(checked));
        let ring = Ring::kept((self.id, "focus"), Self::HEIGHT / 2., window, cx);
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
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::{
        Count, click, focus_first_tab_stop, press, ring_pixels, target,
    };
    use crate::test_support::{laid_out_height, probe};
    use crate::theme::Theme;
    use gpui::{VisualTestContext, WindowAppearance};
    use std::cell::Cell;

    /// Where the thumb's left edge sits inside the track, for a switch at
    /// rest and for one that has just been toggled.
    const THUMB_OFF: f32 = Switch::INSET;
    const THUMB_ON: f32 = Switch::WIDTH - Switch::THUMB - Switch::INSET;

    fn thumb_left(cx: &mut VisualTestContext) -> f32 {
        let track = cx.debug_bounds("probe").expect("laid out");
        let thumb = cx
            .debug_bounds(Switch::THUMB_SELECTOR)
            .expect("the thumb is drawn");
        f32::from(thumb.origin.x - track.origin.x)
    }

    /// A window showing a switch that follows `checked`, with Reduce
    /// Motion set as given.
    fn toggling<'a>(
        cx: &'a mut TestAppContext,
        reduce_motion: bool,
        checked: &Rc<Cell<bool>>,
    ) -> &'a mut VisualTestContext {
        cx.update(|cx| {
            Theme::force(WindowAppearance::Light, cx);
            Theme::set_reduce_motion(reduce_motion, cx);
        });
        let checked = checked.clone();
        probe(cx, move || {
            Switch::new("s", checked.get(), "Enabled").into_any_element()
        })
        .1
    }

    fn redraw(cx: &mut VisualTestContext) {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }

    /// A thumb resting at the end that `checked` names.
    fn resting(checked: bool) -> Tween {
        Tween::new(if checked { 1.0 } else { 0.0 })
    }

    #[test]
    fn a_slide_runs_from_one_end_to_the_other_in_its_time() {
        let start = Instant::now();
        let mut thumb = resting(false);
        assert_eq!(
            thumb_position(&mut thumb, false, SLIDE, start),
            (0.0, false)
        );
        let (position, sliding) = thumb_position(&mut thumb, true, SLIDE, start);
        assert_eq!((position, sliding), (0.0, true));
        let (middle, sliding) = thumb_position(&mut thumb, true, SLIDE, start + SLIDE / 2);
        assert!(sliding && middle > 0.5 && middle < 1.0, "{middle}");
        assert_eq!(
            thumb_position(&mut thumb, true, SLIDE, start + SLIDE),
            (1.0, false)
        );
        assert_eq!(
            thumb_position(&mut thumb, true, SLIDE, start + SLIDE * 3),
            (1.0, false)
        );
    }

    #[test]
    fn a_toggle_mid_slide_turns_around_from_where_the_thumb_is() {
        let start = Instant::now();
        let mut thumb = resting(false);
        thumb_position(&mut thumb, true, SLIDE, start);
        let (middle, _) = thumb_position(&mut thumb, true, SLIDE, start + SLIDE / 2);
        let (turned, sliding) = thumb_position(&mut thumb, false, SLIDE, start + SLIDE / 2);
        assert!(sliding);
        assert_eq!(turned, middle);
        assert_eq!(
            thumb_position(&mut thumb, false, SLIDE, start + SLIDE * 2),
            (0.0, false)
        );
    }

    #[test]
    fn reduced_motion_puts_the_thumb_at_its_end_without_frames() {
        let start = Instant::now();
        let mut thumb = resting(false);
        assert_eq!(
            thumb_position(&mut thumb, true, Duration::ZERO, start),
            (1.0, false)
        );
        assert_eq!(
            thumb_position(&mut thumb, false, Duration::ZERO, start),
            (0.0, false)
        );
        // Motion turned on again in the middle of nothing starts no slide.
        assert_eq!(
            thumb_position(&mut thumb, false, SLIDE, start),
            (0.0, false)
        );
    }

    #[test]
    fn reduced_motion_in_the_middle_of_a_slide_ends_it_at_once() {
        let start = Instant::now();
        let mut thumb = resting(false);
        thumb_position(&mut thumb, true, SLIDE, start);
        thumb_position(&mut thumb, true, SLIDE, start + SLIDE / 4);
        assert_eq!(
            thumb_position(&mut thumb, true, Duration::ZERO, start + SLIDE / 2),
            (1.0, false)
        );
    }

    #[test]
    fn a_repeated_render_does_not_restart_the_slide() {
        let start = Instant::now();
        let mut thumb = resting(false);
        thumb_position(&mut thumb, true, SLIDE, start);
        let (middle, _) = thumb_position(&mut thumb, true, SLIDE, start + SLIDE / 2);
        let (again, sliding) = thumb_position(&mut thumb, true, SLIDE, start + SLIDE / 2);
        assert_eq!((again, sliding), (middle, true));
        assert_eq!(
            thumb_position(&mut thumb, true, SLIDE, start + SLIDE),
            (1.0, false)
        );
    }

    #[gpui::test]
    fn a_switch_at_rest_has_its_thumb_at_the_end_of_its_state(cx: &mut TestAppContext) {
        for (checked, expected) in [(false, THUMB_OFF), (true, THUMB_ON)] {
            let state = Rc::new(Cell::new(checked));
            let cx = toggling(cx, false, &state);
            assert_eq!(thumb_left(cx), expected, "checked {checked}");
        }
    }

    #[gpui::test]
    fn the_thumb_slides_from_its_old_place_when_motion_is_allowed(cx: &mut TestAppContext) {
        let state = Rc::new(Cell::new(false));
        let cx = toggling(cx, false, &state);
        state.set(true);
        redraw(cx);
        let left = thumb_left(cx);
        assert!(
            left < THUMB_ON,
            "the slide has only begun, the thumb is at {left}"
        );
    }

    #[gpui::test]
    fn a_slide_follows_the_executor_clock(cx: &mut TestAppContext) {
        let state = Rc::new(Cell::new(false));
        let cx = toggling(cx, false, &state);
        state.set(true);
        // The slide's clock starts at the first frame that shows the new
        // value.
        redraw(cx);
        assert_eq!(thumb_left(cx), THUMB_OFF);
        cx.executor().advance_clock(SLIDE / 2);
        redraw(cx);
        let middle = thumb_left(cx);
        assert!(
            middle > THUMB_OFF && middle < THUMB_ON,
            "half way through the slide the thumb is at {middle}"
        );
        cx.executor().advance_clock(SLIDE);
        redraw(cx);
        assert_eq!(thumb_left(cx), THUMB_ON);
        // Frames asked for while the slide ran are delivered first; the
        // one drawn after them asks for none.
        cx.update(|window, cx| window.simulate_next_frame(cx));
        redraw(cx);
        let idle = cx.update(|window, cx| window.simulate_next_frame(cx));
        assert_eq!(idle, 0, "a finished slide still asks for frames");
    }

    #[gpui::test]
    fn the_thumb_is_at_its_end_at_once_when_motion_is_reduced(cx: &mut TestAppContext) {
        let state = Rc::new(Cell::new(false));
        let cx = toggling(cx, true, &state);
        state.set(true);
        redraw(cx);
        assert_eq!(thumb_left(cx), THUMB_ON);
        state.set(false);
        redraw(cx);
        assert_eq!(thumb_left(cx), THUMB_OFF);
    }

    /// A switch showing `checked` that records what it is asked to become.
    fn recording(checked: bool, asked: &Rc<std::cell::RefCell<Vec<bool>>>) -> Switch {
        let asked = asked.clone();
        Switch::new("enabled", checked, "Enabled")
            .on_change(move |value, _, _| asked.borrow_mut().push(*value))
    }

    fn asked() -> Rc<std::cell::RefCell<Vec<bool>>> {
        Rc::default()
    }

    #[gpui::test]
    fn the_switch_takes_its_fixed_size(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(Switch::new("s", false, "Enabled")));
        let bounds = cx.debug_bounds("target").expect("laid out");
        assert_eq!(f32::from(bounds.size.width), Switch::WIDTH);
        assert_eq!(f32::from(bounds.size.height), Switch::HEIGHT);
        let height = laid_out_height(cx, || Switch::new("s", true, "Enabled").into_any_element());
        assert_eq!(height, Switch::HEIGHT);
    }

    #[gpui::test]
    fn a_click_asks_for_the_opposite_value(cx: &mut TestAppContext) {
        for shown in [false, true] {
            let asked = asked();
            let (_, cx) = probe(cx, {
                let asked = asked.clone();
                move || target(recording(shown, &asked))
            });
            click(cx);
            assert_eq!(*asked.borrow(), [!shown]);
        }
    }

    #[gpui::test]
    fn enter_and_space_ask_for_the_opposite_value(cx: &mut TestAppContext) {
        let asked = asked();
        let (_, cx) = probe(cx, {
            let asked = asked.clone();
            move || target(recording(true, &asked))
        });
        focus_first_tab_stop(cx);
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(*asked.borrow(), [false, false]);
    }

    #[gpui::test]
    fn a_disabled_switch_asks_for_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || {
                let count = count.clone();
                target(
                    Switch::new("s", false, "Enabled")
                        .disabled(true)
                        .on_change(move |_, _, _| count.bump()),
                )
            }
        });
        click(cx);
        focus_first_tab_stop(cx);
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(count.get(), 0);
        let (before, after) = ring_pixels(
            || {
                Switch::new("s", false, "Enabled")
                    .disabled(true)
                    .into_any_element()
            },
            1,
        );
        assert_eq!(before, after, "a disabled control takes no focus ring");
    }

    #[test]
    fn the_switch_is_a_tab_stop_and_shows_the_focus_ring() {
        let (before, after) =
            ring_pixels(|| Switch::new("s", false, "Enabled").into_any_element(), 1);
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[test]
    fn the_switch_has_the_switch_role_and_its_label() {
        assert_eq!(
            Switch::new("s", true, "Enabled").accessible(),
            &Accessible::labelled(Role::Switch, "Enabled")
        );
    }
}
