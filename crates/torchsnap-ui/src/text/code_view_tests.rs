// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
            (scrolled(&pane, cx)
                - 2.0 * f32::from(crate::theme::Metrics::standard().code_line_height))
            .abs()
                < 0.5,
            "wrap {wrap}"
        );
        cx.simulate_keystrokes("up");
        assert!(
            (scrolled(&pane, cx) - f32::from(crate::theme::Metrics::standard().code_line_height))
                .abs()
                < 0.5,
            "wrap {wrap}"
        );
        cx.simulate_keystrokes("pagedown");
        let paged = scrolled(&pane, cx);
        assert!(
            paged > f32::from(crate::theme::Metrics::standard().code_line_height) + 100.0,
            "wrap {wrap}: {paged}"
        );
        cx.simulate_keystrokes("pageup");
        assert!(
            (scrolled(&pane, cx) - f32::from(crate::theme::Metrics::standard().code_line_height))
                .abs()
                < 0.5,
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
            .h(px(f32::from(
                crate::theme::Metrics::standard().code_line_height,
            ) * self.list.read(cx).row_count() as f32))
            .child(view)
    }
}

#[gpui::test]
fn a_view_exactly_as_tall_as_its_lines_does_not_scroll_focusable_or_not(cx: &mut TestAppContext) {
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
