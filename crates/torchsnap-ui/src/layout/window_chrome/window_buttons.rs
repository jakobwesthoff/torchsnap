// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window buttons of a title bar the app draws: close, minimize and
//! maximize, placed as the desktop's button layout says (ADR 81).

use gpui::{
    Div, InteractiveElement, MouseButton, ParentElement, SharedString, Styled, WindowButton,
    WindowButtonLayout, WindowControls, div,
};

use crate::assets::HeroIconAssets;
use crate::controls::button::Button;
use crate::controls::interaction::Handler;
use crate::flex::h_flex;
use crate::icon::Icon;
use crate::theme::{IconStep, Metrics};
use crate::traits::Sizable;

/// The buttons of the bar's left and right side, in the layout's order,
/// without those the window cannot use: minimize and maximize when the
/// desktop does not offer them, and close when the window may not close.
pub(super) fn sides(
    layout: &WindowButtonLayout,
    controls: &WindowControls,
    closable: bool,
) -> (Vec<WindowButton>, Vec<WindowButton>) {
    let offered = |button: &WindowButton| match button {
        WindowButton::Minimize => controls.minimize,
        WindowButton::Maximize => controls.maximize,
        WindowButton::Close => closable,
    };
    let side = |buttons: &[Option<WindowButton>]| -> Vec<WindowButton> {
        buttons.iter().flatten().copied().filter(offered).collect()
    };
    (side(&layout.left), side(&layout.right))
}

/// The buttons of one side in a row, vertically centred in the bar and
/// kept off its edge. The caller pins the row to its side. A press on a
/// button goes no further, so it does not start a drag of the bar.
pub(super) fn group(
    buttons: &[WindowButton],
    maximized: bool,
    on_close: Option<Handler>,
) -> Option<Div> {
    if buttons.is_empty() {
        return None;
    }
    let row = h_flex()
        .debug_selector(|| "window-buttons".into())
        .absolute()
        .top_0()
        .bottom_0()
        .items_center()
        .gap(Metrics::space(1.5))
        .px(Metrics::space(2.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(
            buttons
                .iter()
                .map(|button| window_button(*button, maximized, on_close.clone())),
        );
    Some(row)
}

/// The Heroicon and the label of a window button. A maximized window's
/// maximize button restores it.
fn face(kind: WindowButton, maximized: bool) -> (&'static str, &'static str) {
    match kind {
        WindowButton::Close => ("x-mark", "Close"),
        WindowButton::Minimize => ("minus", "Minimize"),
        WindowButton::Maximize if maximized => ("arrows-pointing-in", "Restore"),
        WindowButton::Maximize => ("arrows-pointing-out", "Maximize"),
    }
}

fn window_button(kind: WindowButton, maximized: bool, on_close: Option<Handler>) -> Div {
    let (icon, label) = face(kind, maximized);
    let icon = Icon::hero(&HeroIconAssets::new(), icon).size(IconStep::Sm);
    let button = Button::icon(
        SharedString::from(format!("window-{}", kind.id())),
        icon,
        label,
    );
    let button = match kind {
        WindowButton::Close => button.on_click(move |window, cx| {
            if let Some(close) = &on_close {
                close(window, cx);
            }
        }),
        WindowButton::Minimize => button.on_click(|window, _| window.minimize_window()),
        WindowButton::Maximize => button.on_click(|window, _| window.zoom_window()),
    };
    div()
        .debug_selector(move || format!("window-button-{}", kind.id()))
        .child(button.small().window_control())
}

#[cfg(test)]
#[path = "window_buttons_tests.rs"]
mod tests;
