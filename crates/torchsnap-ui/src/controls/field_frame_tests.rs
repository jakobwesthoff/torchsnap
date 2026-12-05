// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, AppContext as _, Bounds, Context, Entity, InteractiveElement, ParentElement,
    Pixels, Render, Styled, TestAppContext, VisualTestContext, div, px,
};

use super::*;
use crate::controls::select::{Select, SelectOption};
use crate::controls::testing::{border_colour, keyboard_input, ring_quad};
use crate::flex::h_flex;
use crate::focus_ring::REACH;
use crate::theme::{self, Metrics};

type Build = Box<dyn Fn(&Entity<TextField>) -> AnyElement>;

/// A window that draws what `build` makes of one text field, 400 px wide,
/// and counts the Escape keys that reach its root.
struct Host {
    field: Entity<TextField>,
    build: Build,
    escapes: Rc<Cell<usize>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let escapes = self.escapes.clone();
        theme::window_root(cx)
            .w(px(400.))
            .on_key_down(move |event, _, _| {
                if event.keystroke.key == "escape" {
                    escapes.set(escapes.get() + 1);
                }
            })
            .child((self.build)(&self.field))
    }
}

struct Mounted {
    field: Entity<TextField>,
    escapes: Rc<Cell<usize>>,
}

fn mount(
    cx: &mut TestAppContext,
    disabled: bool,
    build: impl Fn(&Entity<TextField>) -> AnyElement + 'static,
) -> (Mounted, &mut VisualTestContext) {
    let escapes = Rc::new(Cell::new(0));
    let shared = escapes.clone();
    let (host, cx) = cx.add_window_view(move |window, cx| {
        let field = cx.new(|cx| TextField::new("field", "Name", window, cx));
        field.update(cx, |field, cx| field.set_disabled(disabled, cx));
        Host {
            field,
            build: Box::new(build),
            escapes: shared,
        }
    });
    let field = host.read_with(cx, |host, _| host.field.clone());
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (Mounted { field, escapes }, cx)
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"))
}

fn focus(mounted: &Mounted, cx: &mut VisualTestContext) {
    let handle = mounted
        .field
        .read_with(cx, |field, cx| field.focus_handle(cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.run_until_parked();
}

fn frame(field: &Entity<TextField>) -> AnyElement {
    FieldFrame::new(field.clone()).into_any_element()
}

#[gpui::test]
fn a_frame_is_as_high_as_a_button_of_its_size(cx: &mut TestAppContext) {
    let metrics = Metrics::standard();
    for (size, expected) in [
        (ButtonSize::Small, metrics.control_sm),
        (ButtonSize::Regular, metrics.control_lg),
    ] {
        let (_, cx) = mount(cx, false, move |field| {
            FieldFrame::new(field.clone())
                .with_size(size)
                .into_any_element()
        });
        assert_eq!(
            f32::from(bounds(cx, "field-frame").size.height),
            f32::from(expected),
            "{size:?}"
        );
    }
}

#[gpui::test]
fn a_frame_is_small_unless_told_otherwise(cx: &mut TestAppContext) {
    let (_, cx) = mount(cx, false, frame);
    assert_eq!(
        f32::from(bounds(cx, "field-frame").size.height),
        f32::from(Metrics::standard().control_sm)
    );
}

#[gpui::test]
fn a_frame_and_a_select_of_one_size_and_width_have_the_same_bounds(cx: &mut TestAppContext) {
    for size in [ButtonSize::Small, ButtonSize::Regular] {
        let (_, cx) = mount(cx, false, move |field| {
            div()
                .flex()
                .flex_col()
                .child(FieldFrame::new(field.clone()).width(220.).with_size(size))
                .child(
                    Select::new("level", "Level", vec![SelectOption::new("a", "A")], None)
                        .width(220.)
                        .with_size(size),
                )
                .into_any_element()
        });
        let frame = bounds(cx, "field-frame");
        let select = bounds(cx, "select-trigger");
        assert_eq!(frame.size, select.size, "{size:?}");
        assert_eq!(frame.origin.x, select.origin.x, "{size:?}");
    }
}

#[gpui::test]
fn the_ring_stands_off_the_frame_by_the_reach(cx: &mut TestAppContext) {
    for size in [ButtonSize::Small, ButtonSize::Regular] {
        let (mounted, cx) = mount(cx, false, move |field| {
            FieldFrame::new(field.clone())
                .with_size(size)
                .into_any_element()
        });
        let frame = bounds(cx, "field-frame");
        focus(&mounted, cx);
        keyboard_input(cx);
        let (ring, radius) = ring_quad(cx).expect("a ring while the field has focus");
        let reach = px(REACH);
        assert_eq!(ring.origin, frame.origin - gpui::point(reach, reach));
        assert_eq!(ring.size, frame.size + gpui::size(reach * 2., reach * 2.));
        assert_eq!(radius, f32::from(Metrics::standard().radius_md) + REACH);
    }
}

#[gpui::test]
fn a_disabled_field_shows_no_ring_even_while_it_has_focus(cx: &mut TestAppContext) {
    let (enabled, cx) = mount(cx, false, frame);
    focus(&enabled, cx);
    keyboard_input(cx);
    assert!(ring_quad(cx).is_some(), "the control case");

    let (disabled, cx) = mount(cx, true, frame);
    focus(&disabled, cx);
    keyboard_input(cx);
    assert!(ring_quad(cx).is_none());
}

#[gpui::test]
fn the_border_is_the_input_border_and_turns_danger_while_invalid(cx: &mut TestAppContext) {
    for invalid in [false, true] {
        let (_, cx) = mount(cx, false, move |field| {
            FieldFrame::new(field.clone())
                .invalid(invalid)
                .into_any_element()
        });
        let palette = cx.update(|_, cx| theme::palette(cx));
        let expected = if invalid {
            palette.danger
        } else {
            palette.border_input
        };
        assert_eq!(
            border_colour(cx, "field-frame"),
            Some(expected),
            "invalid: {invalid}"
        );
    }
}

#[gpui::test]
fn the_width_is_the_selects_unless_set_and_a_frame_that_grows_fills_the_row(
    cx: &mut TestAppContext,
) {
    let row = |frame: FieldFrame| {
        h_flex()
            .w(px(400.))
            .gap(px(8.))
            .child(frame)
            .child(div().w(px(100.)).h(px(10.)))
            .into_any_element()
    };
    let (_, cx) = mount(cx, false, move |field| row(FieldFrame::new(field.clone())));
    assert_eq!(
        f32::from(bounds(cx, "field-frame").size.width),
        Select::DEFAULT_WIDTH
    );

    let (_, cx) = mount(cx, false, move |field| {
        row(FieldFrame::new(field.clone()).width(120.))
    });
    assert_eq!(f32::from(bounds(cx, "field-frame").size.width), 120.0);

    let (_, cx) = mount(cx, false, move |field| {
        row(FieldFrame::new(field.clone()).grow())
    });
    assert_eq!(
        f32::from(bounds(cx, "field-frame").size.width),
        400.0 - 8.0 - 100.0,
        "what the sibling and the gap leave"
    );
}

#[gpui::test]
fn a_frame_that_grows_shrinks_below_the_width_of_its_text(cx: &mut TestAppContext) {
    let (mounted, cx) = mount(cx, false, |field| {
        h_flex()
            .w(px(150.))
            .child(FieldFrame::new(field.clone()).grow())
            .into_any_element()
    });
    mounted.field.update_in(cx, |field, window, cx| {
        field.set_text(&"long text ".repeat(40), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(f32::from(bounds(cx, "field-frame").size.width), 150.0);
}

#[gpui::test]
fn the_text_line_is_as_high_as_the_text_of_a_control(cx: &mut TestAppContext) {
    let (_, cx) = mount(cx, false, frame);
    let line = Metrics::standard().text_md.line_height;
    assert_eq!(
        f32::from(bounds(cx, "field-frame-line").size.height),
        f32::from(line)
    );
}

#[gpui::test]
fn an_escape_in_the_field_reaches_the_parent_of_the_frame(cx: &mut TestAppContext) {
    let (mounted, cx) = mount(cx, false, frame);
    focus(&mounted, cx);
    crate::controls::testing::press(cx, "escape");
    assert_eq!(mounted.escapes.get(), 1);
}
