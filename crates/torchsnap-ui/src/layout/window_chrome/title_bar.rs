// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The title bar of the window chrome: the title strip, and where the app
//! draws the frame, the window buttons and the mouse handling that moves,
//! maximizes and opens the window menu.

use gpui::{
    AnyElement, App, Div, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, Styled, Window, div, px,
};
use torchsnap_ui_kit::tokens::TextSize;

use super::window_buttons;
use super::{Chrome, WindowChrome};
use crate::controls::interaction::Handler;
use crate::text::label::ScaleStyled;
use crate::theme;

/// The bar for `title`, or none: a window without a title whose frame the
/// system draws has nothing to show in it. `on_close` is what the drawn
/// close button does; without it there is no close button.
pub(super) fn title_bar(
    title: Option<SharedString>,
    chrome: Chrome,
    on_close: Option<Handler>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if title.is_none() && chrome == Chrome::System {
        return None;
    }
    let palette = theme::palette(cx);
    let bar = div()
        .debug_selector(|| "window-chrome-title-strip".into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(WindowChrome::TITLE_HEIGHT));
    let bar = match title {
        Some(title) => bar.border_b_1().border_color(palette.border).child(
            div()
                .debug_selector(|| "window-chrome-title".into())
                .text_scale(TextSize::Md, &theme::metrics(cx))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text_secondary)
                .child(title),
        ),
        None => bar.absolute().top_0().left_0().w_full(),
    };
    let bar = match chrome {
        Chrome::System => bar,
        Chrome::Client {
            layout,
            controls,
            maximized,
            ..
        } => {
            let (left, right) = window_buttons::sides(&layout, &controls, on_close.is_some());
            moves_the_window(bar, controls.window_menu, window, cx)
                .children(
                    window_buttons::group(&left, maximized, on_close.clone())
                        .map(|group| group.left_0()),
                )
                .children(
                    window_buttons::group(&right, maximized, on_close).map(|group| group.right_0()),
                )
        }
    };
    Some(bar.into_any_element())
}

/// Lets the bar move the window as a title bar the system draws does: a
/// press followed by a move drags it, a double click maximizes or
/// restores it, and a right click opens the system's window menu where the
/// desktop has one.
///
/// The drag starts with the first move after the press, not with the
/// press, so the two presses of a double click without a move both reach
/// the bar.
fn moves_the_window(bar: Div, window_menu: bool, window: &mut Window, cx: &mut App) -> Div {
    let pressed = window.use_keyed_state("window-chrome-pressed", cx, |_, _| false);
    let press = pressed.clone();
    let release = pressed.clone();
    let release_outside = pressed.clone();
    let bar = bar
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if event.click_count >= 2 {
                window.zoom_window();
            } else {
                press.update(cx, |pressed, _| *pressed = true);
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            release.update(cx, |pressed, _| *pressed = false);
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            release_outside.update(cx, |pressed, _| *pressed = false);
        })
        .on_mouse_move(move |_, window, cx| {
            if *pressed.read(cx) {
                pressed.update(cx, |pressed, _| *pressed = false);
                window.start_window_move();
            }
        });
    if window_menu {
        bar.on_mouse_down(MouseButton::Right, |event, window, _| {
            window.show_window_menu(event.position);
        })
    } else {
        bar
    }
}
