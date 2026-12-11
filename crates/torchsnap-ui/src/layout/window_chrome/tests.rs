// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    Decorations, InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement, Styled,
    TestAppContext, VisualTestContext, div, px,
};

use super::*;
use crate::controls::testing::{Count, click_selector};
use crate::test_support::probe;

/// The frame of a window whose frame the app draws, untiled, with the
/// buttons on the right.
pub(super) fn client() -> Chrome {
    tiled(Tiling::default())
}

/// The frame the app draws for a window tiled on the edges of `tiling`.
pub(super) fn tiled(tiling: Tiling) -> Chrome {
    Chrome::Client {
        tiling,
        layout: FALLBACK_LAYOUT,
        controls: WindowControls::default(),
        maximized: false,
    }
}

fn content() -> gpui::Div {
    div().size_full().debug_selector(|| "chrome-content".into())
}

// =========================================================
// The title strip
// =========================================================

#[gpui::test]
fn the_title_strip_takes_its_height_and_the_content_the_rest(cx: &mut TestAppContext) {
    let (frame, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(WindowChrome::new().title("Console").child(content()))
            .into_any_element()
    });
    let strip = cx
        .debug_bounds("window-chrome-title-strip")
        .expect("the strip");
    let body = cx.debug_bounds("chrome-content").expect("the content");
    assert_eq!(f32::from(strip.size.height), 32.0);
    assert_eq!(strip.top(), frame.top());
    assert_eq!(f32::from(body.size.height), 300.0 - 32.0);
}

#[gpui::test]
fn the_title_is_centred(cx: &mut TestAppContext) {
    let (frame, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(WindowChrome::new().title("Console"))
            .into_any_element()
    });
    let title = cx.debug_bounds("window-chrome-title").expect("the title");
    let offset = f32::from(title.center().x - frame.center().x);
    assert!(offset.abs() <= 0.5, "off centre by {offset}");
}

#[gpui::test]
fn without_a_title_the_system_frame_draws_no_bar(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(WindowChrome::new().child(content()))
            .into_any_element()
    });
    assert!(cx.debug_bounds("window-chrome-title-strip").is_none());
    let body = cx.debug_bounds("chrome-content").expect("the content");
    assert_eq!(f32::from(body.size.height), 300.0);
}

/// The window roots leave the background to the chrome, which paints it
/// inside the drawn frame.
#[gpui::test]
fn the_chrome_paints_the_surface(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(WindowChrome::new().title("Console"))
            .into_any_element()
    });
    let surface = cx.update(|_, cx| crate::theme::palette(cx).surface);
    assert!(crate::controls::testing::paints_background(cx, surface));
}

/// A press on a bar the system frames starts nothing. GPUI's test window
/// panics on a window move, so a move started here would fail the test,
/// which guards macOS, where AppKit drags the window.
#[gpui::test]
fn a_press_on_the_system_bar_starts_no_move(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(WindowChrome::new().title("Console").on_close(|_, _| {}))
            .into_any_element()
    });
    drag_across_the_bar(cx);
    assert!(cx.debug_bounds("window-buttons").is_none());
}

fn drag_across_the_bar(cx: &mut VisualTestContext) {
    let strip = cx
        .debug_bounds("window-chrome-title-strip")
        .expect("the strip");
    let start = strip.center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        start + gpui::point(px(5.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::default());
}

// =========================================================
// Who draws the frame
// =========================================================

#[gpui::test]
fn the_window_says_who_draws_the_frame(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || div().into_any_element());
    assert_eq!(
        cx.update(|window, cx| Chrome::of(window, cx)),
        Chrome::System
    );

    let tiling = Tiling {
        left: true,
        ..Tiling::default()
    };
    let handle = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(handle, Decorations::Client { tiling });
    let chrome = cx.update(|window, cx| Chrome::of(window, cx));
    let Chrome::Client {
        tiling: reported,
        controls,
        maximized,
        ..
    } = chrome
    else {
        panic!("the app draws the frame: {chrome:?}");
    };
    assert_eq!(reported, tiling);
    assert_eq!(controls, WindowControls::default());
    assert!(!maximized);
}

#[test]
fn only_a_corner_between_two_free_edges_is_round() {
    let radius = px(WindowChrome::CORNER_RADIUS);
    assert_eq!(Chrome::System.corner_radii(), Corners::default());
    assert_eq!(client().corner_radii(), Corners::all(radius));
    let left_half = tiled(Tiling {
        top: true,
        bottom: true,
        left: true,
        right: false,
    });
    let radii = left_half.corner_radii();
    assert_eq!(
        (
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left
        ),
        (px(0.), px(0.), px(0.), px(0.)),
    );
    let top_tiled = tiled(Tiling {
        top: true,
        ..Tiling::default()
    });
    let radii = top_tiled.corner_radii();
    assert_eq!(
        (
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left
        ),
        (px(0.), px(0.), radius, radius),
    );
}

// =========================================================
// A frame the app draws
// =========================================================

/// A window whose decorations change while it is open draws the buttons
/// at once, although GPUI does not draw it again for the change.
#[gpui::test]
fn the_bar_follows_a_change_of_the_decorations(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(WindowChrome::new().title("Console").on_close(|_, _| {}))
            .into_any_element()
    });
    assert!(cx.debug_bounds("window-button-close").is_none());
    let handle = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(
        handle,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("window-button-close").is_some());
}

#[gpui::test]
fn the_close_button_runs_on_close(cx: &mut TestAppContext) {
    let closed = Count::default();
    let (_, cx) = probe(cx, {
        let closed = closed.clone();
        move || {
            let closed = closed.clone();
            div()
                .h(px(300.))
                .child(
                    WindowChrome::new()
                        .title("Console")
                        .chrome(client())
                        .on_close(move |_, _| closed.bump()),
                )
                .into_any_element()
        }
    });
    click_selector(cx, "window-button-close");
    assert_eq!(closed.get(), 1);
}

#[gpui::test]
fn a_window_that_may_not_close_draws_no_close_button(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(
                WindowChrome::new()
                    .title("Welcome")
                    .chrome(client())
                    .closable(false)
                    .on_close(|_, _| {}),
            )
            .into_any_element()
    });
    assert!(cx.debug_bounds("window-button-close").is_none());
    assert!(cx.debug_bounds("window-button-minimize").is_some());
}

/// The buttons sit in the bar, off its edge, on the side the layout names.
#[gpui::test]
fn the_buttons_sit_in_the_bar_on_their_side(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(
                WindowChrome::new()
                    .title("Console")
                    .chrome(client())
                    .on_close(|_, _| {}),
            )
            .into_any_element()
    });
    let strip = cx
        .debug_bounds("window-chrome-title-strip")
        .expect("the strip");
    let close = cx
        .debug_bounds("window-button-close")
        .expect("the close button");
    let minimize = cx
        .debug_bounds("window-button-minimize")
        .expect("the minimize button");
    assert!(close.top() > strip.top() && close.bottom() < strip.bottom());
    let off_centre = f32::from(close.center().y - strip.center().y);
    assert!(off_centre.abs() <= 0.5, "off centre by {off_centre}");
    assert!(minimize.right() < close.left());
    assert_eq!(strip.right() - close.right(), px(8.));
}

/// A press on a button reaches the button only, so it starts no drag of
/// the bar (GPUI's test window panics on a window move).
#[gpui::test]
fn a_press_on_a_button_starts_no_move(cx: &mut TestAppContext) {
    let closed = Count::default();
    let (_, cx) = probe(cx, {
        let closed = closed.clone();
        move || {
            let closed = closed.clone();
            div()
                .h(px(300.))
                .child(
                    WindowChrome::new()
                        .title("Console")
                        .chrome(client())
                        .on_close(move |_, _| closed.bump()),
                )
                .into_any_element()
        }
    });
    let close = cx
        .debug_bounds("window-button-close")
        .expect("the close button")
        .center();
    cx.simulate_mouse_down(close, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        close + gpui::point(px(2.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(close, MouseButton::Left, Modifiers::default());
    assert_eq!(closed.get(), 1);
}

/// Without a title the bar floats over the top of the content, which
/// keeps the whole window.
#[gpui::test]
fn an_untitled_bar_floats_over_the_content(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(
                WindowChrome::new()
                    .chrome(tiled(Tiling::tiled()))
                    .on_close(|_, _| {})
                    .child(content()),
            )
            .into_any_element()
    });
    let strip = cx
        .debug_bounds("window-chrome-title-strip")
        .expect("the bar");
    let body = cx.debug_bounds("chrome-content").expect("the content");
    assert_eq!(strip.top(), body.top());
    assert_eq!(f32::from(strip.size.height), 32.0);
    assert_eq!(f32::from(body.size.height), 300.0);
    assert!(cx.debug_bounds("window-chrome-title").is_none());
}

// =========================================================
// Moving the window by its drawn bar
// =========================================================
//
// GPUI's test window has no move, maximize or window menu and panics with
// "not implemented" when asked for one. These tests take that panic as
// the sign that the bar asked the window.

fn drawn_bar(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_, cx) = probe(cx, || {
        div()
            .h(px(300.))
            .child(WindowChrome::new().title("Console").chrome(client()))
            .into_any_element()
    });
    cx
}

#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_drag_on_the_drawn_bar_moves_the_window(cx: &mut TestAppContext) {
    drag_across_the_bar(drawn_bar(cx));
}

#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_double_click_on_the_drawn_bar_maximizes_the_window(cx: &mut TestAppContext) {
    let cx = drawn_bar(cx);
    let centre = cx
        .debug_bounds("window-chrome-title-strip")
        .expect("the strip")
        .center();
    cx.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Left,
        position: centre,
        modifiers: Modifiers::default(),
        click_count: 2,
        first_mouse: false,
    });
}

#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_right_click_on_the_drawn_bar_opens_the_window_menu(cx: &mut TestAppContext) {
    let cx = drawn_bar(cx);
    let centre = cx
        .debug_bounds("window-chrome-title-strip")
        .expect("the strip")
        .center();
    cx.simulate_mouse_down(centre, MouseButton::Right, Modifiers::default());
}

/// A press and release without a move between them leave the window
/// where it is, so the second press of a double click still reaches the
/// bar.
#[gpui::test]
fn a_click_on_the_drawn_bar_leaves_the_window_in_place(cx: &mut TestAppContext) {
    let cx = drawn_bar(cx);
    let centre = cx
        .debug_bounds("window-chrome-title-strip")
        .expect("the strip")
        .center();
    cx.simulate_mouse_down(centre, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(centre, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        centre + gpui::point(px(5.), px(0.)),
        None,
        Modifiers::default(),
    );
}
