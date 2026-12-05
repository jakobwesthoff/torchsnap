// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `animate`: a pulse, a slide, or a spin of the icon below. Under the
//! system's Reduce Motion setting the child draws still.
//!
//! A pulse is what a placeholder does, so it shows its child only once the
//! host's loading wait has passed, as every placeholder of the host does:
//! content that arrives within the wait never flashes a placeholder.
//!
//! A pulse draws elements of its own around the child, so they take over
//! the child's sizing in the parent and the child fills them, as below an
//! actionable (`super::wrap`). A slide's track fills its parent, since the
//! child moves across the parent; it takes only the child's grid
//! placement, and the child keeps its sizes against the track. A spin
//! draws no element of its own.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, App, IntoElement, ParentElement, Styled, Window, div,
    prelude::FluentBuilder,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::AnimateProps;
use torchsnap_ui_kit::tokens::Animation;

use super::{Context, TreeOwner, only_child, style};
use crate::theme::Theme;

/// One cycle of a `pulse` and of a `slide`.
const PULSE_PERIOD: Duration = Duration::from_millis(1400);

/// The part of its parent's width a sliding child starts left of the
/// parent at, so it enters from outside.
pub(super) const SLIDE_LEAD: f32 = 0.4;

pub(super) fn render<A: Clone + 'static>(
    props: &AnimateProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let still = Theme::of(cx).reduce_motion;
    let id = context.part("animate");
    match props.animation {
        Animation::Spin => {
            let inner = Context {
                spin: (!still).then_some(id),
                ..context.clone()
            };
            only_child(&props.child, &inner, owner, window, cx)
        }
        Animation::Pulse => {
            let (waiting, taken) = super::wrap(div(), &props.child, context);
            let child = only_child(&props.child, &context.in_element(taken), owner, window, cx);
            // The wait is no motion, so it holds under Reduce Motion too.
            let pulse = if still {
                child
            } else {
                let pulsing = div().flex().flex_col();
                let pulsing = if taken {
                    style::fill_wrapper(pulsing)
                } else {
                    pulsing
                };
                pulsing
                    .child(child)
                    .with_animation(id, pulse(), |element, opacity| element.opacity(opacity))
                    .into_any_element()
            };
            let wait = window.use_keyed_state(context.part("wait"), cx, |_, _| {
                crate::loading::Debounce::default()
            });
            // The child keeps its room while it waits, so nothing moves when
            // it appears.
            let shown = crate::loading::Debounce::passed(&wait, cx);
            waiting
                .when(!shown, |waiting| waiting.opacity(0.0))
                .child(pulse)
                .into_any_element()
        }
        _ if still => only_child(&props.child, context, owner, window, cx),
        Animation::Slide => {
            let child = only_child(&props.child, &context.in_element(false), owner, window, cx);
            // The mover is as wide as the track, so a child sized by a share
            // of its parent takes a share of the track.
            let mover = div()
                .absolute()
                .top_0()
                .bottom_0()
                .w_full()
                .child(child)
                .with_animation(
                    id,
                    gpui::Animation::new(PULSE_PERIOD).repeat(),
                    |element, progress| element.left(gpui::relative(slide_offset(progress))),
                );
            let track = div().relative().size_full().overflow_hidden();
            let track = match &props.child {
                Primitive::Div(child) => style::apply_placement(track, &child.sizing, context.grid),
                _ => track,
            };
            track.child(mover).into_any_element()
        }
    }
}

/// The opacity cycle of a pulse, which a picture's placeholder on its way
/// pulses by too.
pub(super) fn pulse() -> gpui::Animation {
    gpui::Animation::new(PULSE_PERIOD)
        .repeat()
        .with_easing(gpui::pulsating_between(0.4, 1.0))
}

/// Where a sliding child's left edge stands at `progress` of a cycle, as a
/// share of its parent's width: from [`SLIDE_LEAD`] left of the parent to
/// its right edge.
fn slide_offset(progress: f32) -> f32 {
    -SLIDE_LEAD + (1.0 + SLIDE_LEAD) * progress
}
