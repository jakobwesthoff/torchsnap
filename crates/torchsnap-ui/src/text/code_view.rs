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

use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::scroll::VirtualList;
use crate::theme::{self, Theme};

/// The height of one line of code.
pub const CODE_LINE_HEIGHT: f32 = 20.0;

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
                    let distance = match event.keystroke.key.as_str() {
                        "up" => -CODE_LINE_HEIGHT,
                        "down" => CODE_LINE_HEIGHT,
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
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{AppContext as _, Context, FocusHandle, Render, TestAppContext, VisualTestContext};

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

    #[test]
    fn the_newline_that_ends_a_text_starts_no_line_of_its_own() {
        let rows =
            |text: &str| -> Vec<String> { lines(text).iter().map(ToString::to_string).collect() };
        assert_eq!(rows("a\nb\n"), ["a", "b"]);
        assert_eq!(rows("a\r\nb\r\n"), ["a", "b"]);
        // Only the last break ends the text; an empty line before it stays.
        assert_eq!(rows("a\n\n"), ["a", ""]);
        assert_eq!(rows("\n"), [""]);
    }

    #[gpui::test]
    fn a_text_ending_in_a_newline_counts_its_lines_without_it(cx: &mut TestAppContext) {
        let list = cx.new(|_| code_list("code", "a\nb\n", false));
        let accessible = cx.update(|cx| CodeView::new(list, cx).accessible());
        assert_eq!(
            accessible,
            Accessible::labelled(Role::Group, "Code").described("2 lines")
        );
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

    // ---------------------------------------------------------
    // Focus and keys
    // ---------------------------------------------------------

    struct FocusablePane {
        list: Entity<VirtualList>,
        focus: FocusHandle,
    }

    impl Render for FocusablePane {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(320.))
                .h(px(160.))
                .child(CodeView::new(self.list.clone(), cx).focusable(&self.focus))
        }
    }

    /// A focusable view of 200 lines, wrapped or not, after its first
    /// frames.
    fn mount_focusable(
        cx: &mut TestAppContext,
        wrap: bool,
    ) -> (Entity<FocusablePane>, &mut VisualTestContext) {
        let text = (0..200)
            .map(|ix| format!("line {ix}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (pane, cx) = cx.add_window_view(move |_, cx| FocusablePane {
            list: cx.new(|_| code_list("code", &text, wrap)),
            focus: cx.focus_handle(),
        });
        settle(cx);
        (pane, cx)
    }

    fn scrolled(pane: &Entity<FocusablePane>, cx: &mut VisualTestContext) -> f32 {
        let list = cx.read_entity(pane, |pane, _| pane.list.clone());
        cx.read_entity(&list, |list, _| list.metrics().offset)
    }

    fn focus(pane: &Entity<FocusablePane>, cx: &mut VisualTestContext) {
        let focus = cx.read_entity(pane, |pane, _| pane.focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        settle(cx);
    }

    #[gpui::test]
    fn the_keys_scroll_the_focused_view(cx: &mut TestAppContext) {
        for wrap in [false, true] {
            let (pane, cx) = mount_focusable(cx, wrap);
            focus(&pane, cx);

            cx.simulate_keystrokes("down down");
            assert!(
                (scrolled(&pane, cx) - 2.0 * CODE_LINE_HEIGHT).abs() < 0.5,
                "wrap {wrap}"
            );
            cx.simulate_keystrokes("up");
            assert!(
                (scrolled(&pane, cx) - CODE_LINE_HEIGHT).abs() < 0.5,
                "wrap {wrap}"
            );
            cx.simulate_keystrokes("pagedown");
            let paged = scrolled(&pane, cx);
            assert!(paged > CODE_LINE_HEIGHT + 100.0, "wrap {wrap}: {paged}");
            cx.simulate_keystrokes("pageup");
            assert!(
                (scrolled(&pane, cx) - CODE_LINE_HEIGHT).abs() < 0.5,
                "wrap {wrap}"
            );
            cx.simulate_keystrokes("up up up");
            assert_eq!(scrolled(&pane, cx), 0.0, "wrap {wrap}: past the top");
        }
    }

    #[gpui::test]
    fn the_keys_do_nothing_while_the_view_is_not_focused(cx: &mut TestAppContext) {
        let (pane, cx) = mount_focusable(cx, false);
        cx.simulate_keystrokes("down pagedown");
        assert_eq!(scrolled(&pane, cx), 0.0);
    }

    #[gpui::test]
    fn a_focusable_view_is_a_tab_stop(cx: &mut TestAppContext) {
        let (pane, cx) = mount_focusable(cx, false);
        crate::controls::testing::focus_first_tab_stop(cx);
        let focus = cx.read_entity(&pane, |pane, _| pane.focus.clone());
        assert!(cx.update(|window, _| focus.is_focused(window)));
    }

    // ---------------------------------------------------------
    // Room
    // ---------------------------------------------------------

    struct Exact {
        list: Entity<VirtualList>,
        focus: FocusHandle,
        focusable: bool,
    }

    impl Render for Exact {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let view = CodeView::new(self.list.clone(), cx);
            let view = if self.focusable {
                view.focusable(&self.focus)
            } else {
                view
            };
            div()
                .w(px(320.))
                .h(px(CODE_LINE_HEIGHT * self.list.read(cx).row_count() as f32))
                .child(view)
        }
    }

    #[gpui::test]
    fn a_view_exactly_as_tall_as_its_lines_does_not_scroll_focusable_or_not(
        cx: &mut TestAppContext,
    ) {
        for (wrap, focusable) in [(false, false), (false, true), (true, false), (true, true)] {
            let (pane, cx) = cx.add_window_view(move |_, cx| Exact {
                list: cx.new(|_| code_list("code", "one\ntwo", wrap)),
                focus: cx.focus_handle(),
                focusable,
            });
            settle(cx);
            let list = cx.read_entity(&pane, |pane, _| pane.list.clone());
            let metrics = cx.read_entity(&list, |list, _| list.metrics());
            assert!(
                !metrics.is_scrollable(),
                "wrap {wrap}, focusable {focusable}: {metrics:?}"
            );
        }
    }
}
