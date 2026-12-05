// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inline frame: a gadget-drawn view of one answer, above the rows
//! of a search or above a view's list (ADR 0120).
//!
//! The frame is as tall as its content, between 56 and 140 points, and
//! clips what does not fit. Text wraps at the frame's width; the gadget
//! limits a text with `max_lines` if it wants to. The caller reads the
//! frame's laid-out height back (`on_measure`) for its page arithmetic,
//! since a wrapped text's height is only known once GPUI laid it out.
//!
//! For assistive technology the frame is one option of its list, which
//! the caller names; the nodes inside are hidden from the tree, as a
//! row's title and subtitle are.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use gpui::{App, ClickEvent, MouseMoveEvent, SharedString, Window, canvas, div, prelude::*, px};
use torchsnap_gadget_ui::ui::layout::{HOST, INLINE_MAX_HEIGHT, INLINE_MIN_HEIGHT};
use torchsnap_gadget_ui::ui::{Axis, ValidNode};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::time_label::TimeSource;
use torchsnap_ui::theme::Theme;

use super::content::{Drawer, InlineIcon};

/// The id of the frame, and the selector tests find it by.
pub const FRAME_ID: &str = "inline-view";
/// The same for the box that holds the content inside the frame.
pub const CONTENT_ID: &str = "inline-content";

/// Room left and right of the content, and the selection border's width.
const PADDING_X: f32 = 16.0;
const BORDER: f32 = 2.0;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App)>;
type MeasureHandler = Box<dyn Fn(f32, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct InlineFrame<I: Eq + Hash + 'static> {
    /// What the frame is for assistive technology: an option of its list.
    accessible: Accessible,
    content: Arc<ValidNode<I>>,
    selected: bool,
    icons: HashMap<I, InlineIcon>,
    time_source: Arc<dyn TimeSource>,
    on_click: Option<ClickHandler>,
    on_mouse_move: Option<MouseMoveHandler>,
    on_measure: Option<MeasureHandler>,
}

impl<I: Eq + Hash + 'static> InlineFrame<I> {
    pub fn new(
        accessible: Accessible,
        content: Arc<ValidNode<I>>,
        icons: HashMap<I, InlineIcon>,
        time_source: Arc<dyn TimeSource>,
    ) -> Self {
        Self {
            accessible,
            content,
            selected: false,
            icons,
            time_source,
            on_click: None,
            on_mouse_move: None,
            on_measure: None,
        }
    }

    /// Draws the frame's selection; its option says so on its own.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    #[must_use]
    pub fn on_mouse_move(
        mut self,
        handler: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_move = Some(Box::new(handler));
        self
    }

    /// Runs with the frame's height each time it is laid out.
    #[must_use]
    pub fn on_measure(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_measure = Some(Box::new(handler));
        self
    }
}

impl<I: Eq + Hash + 'static> RenderOnce for InlineFrame<I> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let drawer = Drawer {
            palette: theme.colors,
            metrics: theme.metrics,
            mono: theme.fonts.mono,
            icons: &self.icons,
            time_source: &self.time_source,
            spoken: false,
            state: SharedString::new_static("inline"),
            room: INLINE_MAX_HEIGHT,
            fill: false,
            markdown: &HashMap::new(),
            on_link: None,
            images: &HashMap::new(),
            requests: &std::cell::RefCell::new(Vec::new()),
        };
        let content = drawer.node(&self.content, Axis::Vertical, window, cx);
        let measure = self.on_measure;

        self.accessible
            .apply(div().id(FRAME_ID))
            .debug_selector(|| FRAME_ID.into())
            .relative()
            .w_full()
            .min_h(px(INLINE_MIN_HEIGHT))
            .max_h(px(INLINE_MAX_HEIGHT))
            .overflow_hidden()
            .flex()
            .flex_col()
            .pl(px(PADDING_X - BORDER))
            .pr(px(PADDING_X))
            .py(px(HOST.frame_padding_y))
            .border_l(px(BORDER))
            .border_color(if self.selected {
                theme.colors.accent
            } else {
                gpui::transparent_black()
            })
            .when(self.selected, |frame| frame.bg(theme.colors.selection))
            .when_some(self.on_mouse_move, |frame, handler| {
                frame.on_mouse_move(handler)
            })
            .when_some(self.on_click, |frame, handler| frame.on_click(handler))
            .child(
                // The frame speaks for its content, so the nodes inside
                // stay out of the tree.
                Accessible::new(Role::Group)
                    .hidden()
                    .apply(div().id(CONTENT_ID))
                    .debug_selector(|| CONTENT_ID.into())
                    .w_full()
                    // The box keeps its content's height, which the frame
                    // clips; a shrunk box would let its text spill out.
                    .flex_shrink_0()
                    // Centres content shorter than the frame's minimum.
                    // Auto margins give way to content that overflows, so
                    // taller content starts at the top and the clip takes
                    // its end.
                    .my_auto()
                    .child(content),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        if let Some(measure) = &measure {
                            measure(f32::from(bounds.size.height), window, cx);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full(),
            )
    }
}
