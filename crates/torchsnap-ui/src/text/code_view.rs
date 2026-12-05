// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A block of monospaced text, such as a copied snippet or a log, that
//! scrolls by itself and lays out only the lines near its viewport, so a
//! text of many thousand lines costs no more per frame than a short one.
//!
//! The lines live in a [`VirtualList`] the caller keeps as an entity
//! ([`code_list`]); [`CodeView`] draws it in the pane with the view's
//! name for assistive technology. Without wrapping every line is one
//! 20 point row and a line wider than the pane is cut at its edge: the
//! pane never scrolls sideways. With wrapping a long line takes as many
//! rows as it needs, measured as it comes into view.
//!
//! A view made [`focusable`](CodeView::focusable) is a tab stop: focused,
//! Up and Down scroll it by a line and Page Up and Page Down by a page.

use crate::text::label::ScaleStyled;
use std::sync::Arc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    AnyElement, App, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::scroll::VirtualList;
use crate::theme::{self, Metrics, Theme};

/// The space between the pane's edge and the text.
const PADDING_X: f32 = 12.0;

/// The lines of `text`, split at `\n`. A `\r` before the break is dropped,
/// so text copied from Windows shows no stray mark. The break that ends
/// the text closes its last line and opens none, so "a\nb\n" is two lines;
/// an empty text is one empty line.
fn lines(text: &str) -> Arc<[SharedString]> {
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .map(|line| SharedString::from(line.strip_suffix('\r').unwrap_or(line).to_owned()))
        .collect()
}

/// The list that holds `text` one line per row. Keep it as an entity and
/// draw it with [`CodeView`].
pub fn code_list(id: impl Into<ElementId>, text: &str, wrap: bool) -> VirtualList {
    code_list_observed(id, text, wrap, |_| {})
}

/// [`code_list`] that calls `observe` with the index of every row it
/// draws, for tests that count the rows a frame lays out.
fn code_list_observed(
    id: impl Into<ElementId>,
    text: &str,
    wrap: bool,
    observe: impl Fn(usize) + 'static,
) -> VirtualList {
    let lines = lines(text);
    let count = lines.len();
    let render_row = move |ix: usize, _: &mut Window, cx: &mut App| {
        observe(ix);
        let line = lines.get(ix).cloned().unwrap_or_default();
        code_line(line, wrap, cx)
    };
    if wrap {
        VirtualList::variable(id, count, Metrics::standard().code_line_height, render_row)
    } else {
        VirtualList::uniform(id, count, render_row)
    }
}

fn code_line(line: SharedString, wrap: bool, cx: &App) -> AnyElement {
    let theme = Theme::of(cx);
    let metrics = theme.metrics;
    let row = div()
        .w_full()
        .px(px(PADDING_X))
        .font_family(theme.fonts.mono)
        .text_scale_size(TextSize::Sm, &metrics)
        .line_height(metrics.code_line_height)
        .text_color(theme::palette(cx).text);
    let row = if wrap {
        row.min_h(metrics.code_line_height)
    } else {
        row.h(metrics.code_line_height)
            .whitespace_nowrap()
            .overflow_hidden()
    };
    row.child(line).into_any_element()
}

/// Draws a [`code_list`] filling its parent.
#[derive(IntoElement)]
pub struct CodeView {
    list: Entity<VirtualList>,
    label: SharedString,
    line_count: usize,
    focus: Option<FocusHandle>,
}

impl CodeView {
    pub fn new(list: Entity<VirtualList>, cx: &App) -> Self {
        let line_count = list.read(cx).row_count();
        Self {
            list,
            label: "Code".into(),
            line_count,
            focus: None,
        }
    }

    /// Makes the view a tab stop through `focus`, which outlives the frame
    /// and becomes a tab stop itself. Focused, the view scrolls with the
    /// keys and shows an accent border.
    #[must_use]
    pub fn focusable(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone().tab_stop(true));
        self
    }

    /// The name assistive technology reads for the view, "Code" unless
    /// set.
    #[must_use]
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Only the lines in view are drawn, so the view tells how many there
    /// are in all.
    fn accessible(&self) -> Accessible {
        let lines = match self.line_count {
            1 => "1 line".to_owned(),
            count => format!("{count} lines"),
        };
        Accessible::labelled(Role::Group, self.label.clone()).described(lines)
    }
}

impl RenderOnce for CodeView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let accessible = self.accessible();
        let id = ElementId::named_usize("code-view", self.list.entity_id().as_u64() as usize);
        let view = div().id(id).relative().size_full().min_h_0();
        let mut ring = None;
        let view = match &self.focus {
            None => view,
            Some(focus) => {
                let list = self.list.clone();
                // The ring lies over the view, so the border does not take
                // room from the lines: a view as tall as its lines would
                // otherwise scroll by the border's width.
                ring = Some(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .border_1()
                        .border_color(if focus.is_focused(window) {
                            theme::palette(cx).accent
                        } else {
                            gpui::transparent_black()
                        }),
                );
                view.track_focus(focus).on_key_down(move |event, _, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    let page = list.read(cx).metrics().viewport;
                    let line = f32::from(theme::metrics(cx).code_line_height);
                    let distance = match event.keystroke.key.as_str() {
                        "up" => -line,
                        "down" => line,
                        "pageup" => -page,
                        "pagedown" => page,
                        _ => return,
                    };
                    list.update(cx, |list, cx| list.scroll_by(distance, cx));
                    cx.stop_propagation();
                })
            }
        };
        accessible.apply(view.child(self.list).children(ring))
    }
}

#[cfg(test)]
#[path = "code_view_tests.rs"]
mod tests;
