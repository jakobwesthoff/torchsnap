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

use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::scroll::VirtualList;
use crate::theme::{self, Theme};

/// The height of one line of code.
pub const CODE_LINE_HEIGHT: f32 = 20.0;

/// The space between the pane's edge and the text.
const PADDING_X: f32 = 12.0;

/// The lines of `text`, split at `\n`. A `\r` before the break is dropped,
/// so text copied from Windows shows no stray mark.
fn lines(text: &str) -> Arc<[SharedString]> {
    text.split('\n')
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
        VirtualList::variable(id, count, px(CODE_LINE_HEIGHT), render_row)
    } else {
        VirtualList::uniform(id, count, render_row)
    }
}

fn code_line(line: SharedString, wrap: bool, cx: &App) -> AnyElement {
    let theme = Theme::of(cx);
    let row = div()
        .w_full()
        .px(px(PADDING_X))
        .font_family(theme.fonts.mono)
        .text_size(px(12.))
        .line_height(px(CODE_LINE_HEIGHT))
        .text_color(theme::palette(cx).text_primary);
    let row = if wrap {
        row.min_h(px(CODE_LINE_HEIGHT))
    } else {
        row.h(px(CODE_LINE_HEIGHT))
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
}

impl CodeView {
    pub fn new(list: Entity<VirtualList>, cx: &App) -> Self {
        let line_count = list.read(cx).row_count();
        Self {
            list,
            label: "Code".into(),
            line_count,
        }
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let accessible = self.accessible();
        let id = ElementId::named_usize("code-view", self.list.entity_id().as_u64() as usize);
        accessible.apply(div().id(id).size_full().min_h_0().child(self.list))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{AppContext as _, Context, Render, TestAppContext, VisualTestContext};

    use super::*;

    #[test]
    fn a_text_becomes_one_row_per_line_without_carriage_returns() {
        let split = lines("first\r\nsecond\n\nlast");
        let split: Vec<&str> = split.iter().map(SharedString::as_ref).collect();
        assert_eq!(split, ["first", "second", "", "last"]);
    }

    #[test]
    fn an_empty_text_is_one_empty_line() {
        assert_eq!(lines("").len(), 1);
    }

    #[gpui::test]
    fn the_view_is_named_and_says_how_many_lines_it_holds(cx: &mut TestAppContext) {
        let list = cx.new(|_| code_list("code", "a\nb\nc", false));
        let accessible = cx.update(|cx| CodeView::new(list.clone(), cx).accessible());
        assert_eq!(
            accessible,
            Accessible::labelled(Role::Group, "Code").described("3 lines")
        );
        let one = cx.new(|_| code_list("one", "a", false));
        let accessible = cx.update(|cx| CodeView::new(one, cx).aria_label("Snippet").accessible());
        assert_eq!(
            accessible,
            Accessible::labelled(Role::Group, "Snippet").described("1 line")
        );
    }

    struct Pane {
        list: Entity<VirtualList>,
    }

    impl Render for Pane {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(320.))
                .h(px(160.))
                .child(CodeView::new(self.list.clone(), cx))
        }
    }

    fn settle(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        cx.run_until_parked();
    }

    #[gpui::test]
    fn only_the_lines_near_the_viewport_are_drawn(cx: &mut TestAppContext) {
        let text = (0..10_000)
            .map(|ix| format!("line {ix}"))
            .collect::<Vec<_>>()
            .join("\n");
        for wrap in [false, true] {
            let drawn = Rc::new(RefCell::new(std::collections::HashSet::new()));
            let seen = drawn.clone();
            let list = cx.new(|_| {
                code_list_observed("code", &text, wrap, move |ix| {
                    seen.borrow_mut().insert(ix);
                })
            });
            let (_, window) = cx.add_window_view(|_, _| Pane { list });
            settle(window);
            let distinct = drawn.borrow().len();
            assert!(
                distinct > 0 && distinct < 40,
                "wrap {wrap}: {distinct} of 10 000 lines were drawn"
            );
        }
    }
}
