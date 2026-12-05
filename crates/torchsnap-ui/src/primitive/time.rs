// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `time`: a point in time written out by the host, which keeps a
//! relative one current, in its colour per state like a `text`'s.

use std::rc::Rc;
use std::time::Duration;

use gpui::{AnyElement, App, IntoElement, ParentElement, Window, div};
use torchsnap_ui_kit::primitives::TimeProps;
use torchsnap_ui_kit::tokens::TimeStyle;

use super::{Context, TreeOwner, look, style};
use crate::controls::time_label::{self, Now};
use crate::theme::Theme;

pub(super) fn render<A: Clone + 'static>(
    props: &TimeProps,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::of(cx);
    let color = look::color_in(props.color, &props.color_in, context);
    let colour = style::colour(color, &theme);
    let frame = style::text_style(
        div(),
        props.size,
        props.weight,
        props.family,
        colour,
        &theme,
    );
    let written_style = match props.style {
        TimeStyle::Relative => time_label::TimeStyle::Relative,
        TimeStyle::Date => time_label::TimeStyle::Date,
        TimeStyle::DateTime => time_label::TimeStyle::DateTime,
    };
    if written_style != time_label::TimeStyle::Relative {
        let written = time_label::format_time(written_style, props.unix_seconds, owner.now());
        return look::with_pointer_colours(frame.child(written), &props.color_in, context, &theme);
    }
    // A relative time ages, so it is a view of its own that redraws every
    // minute while it is drawn.
    let clock = owner.clone();
    let now: Rc<dyn Fn() -> Now> = Rc::new(move || clock.now());
    let label = window.use_keyed_state(context.part("time"), cx, |_, cx| {
        LiveTime::new(now.clone(), cx)
    });
    let unix_seconds = props.unix_seconds;
    label.update(cx, |label, _| {
        label.unix_seconds = unix_seconds;
        label.now = now;
    });
    look::with_pointer_colours(frame.child(label), &props.color_in, context, &theme)
}

/// A relative time that redraws every [`REDRAW_INTERVAL`] while it is drawn, read
/// from the owner's clock and the value of the latest tree.
pub(super) struct LiveTime {
    pub(super) unix_seconds: i64,
    now: Rc<dyn Fn() -> Now>,
    /// Dropped with the label, and the timer with it.
    _tick: gpui::Task<()>,
}

/// How often a relative time redraws: the finest step it writes is a
/// minute.
const REDRAW_INTERVAL: Duration = Duration::from_secs(60);

impl LiveTime {
    pub(super) fn new(now: Rc<dyn Fn() -> Now>, cx: &mut gpui::Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REDRAW_INTERVAL).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            unix_seconds: 0,
            now,
            _tick: tick,
        }
    }

    pub(super) fn text(&self) -> String {
        time_label::format_time(
            time_label::TimeStyle::Relative,
            self.unix_seconds,
            (self.now)(),
        )
    }
}

impl gpui::Render for LiveTime {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        self.text()
    }
}
