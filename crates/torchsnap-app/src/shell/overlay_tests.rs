// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    TestAppContext, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions, point, px, size,
};
use torchsnap_platform::{OverlayCreation, Placed, Rect};

use super::{apply, display_bounds, window_options};
use crate::shell::spec::WindowSpec;
use crate::windows::launcher::Launcher;

/// The launcher's options as they were before the overlay chose kind,
/// focus and show, field by field.
fn assert_launcher_options_of_a_popup(options: &WindowOptions) {
    let Some(WindowBounds::Windowed(bounds)) = options.window_bounds else {
        panic!("the launcher opens windowed: {:?}", options.window_bounds);
    };
    assert_eq!(bounds.origin, point(px(0.), px(0.)));
    assert!(options.titlebar.is_none());
    assert_eq!(options.window_decorations, None);
    assert_eq!(options.kind, WindowKind::PopUp);
    assert_eq!(
        options.window_background,
        WindowBackgroundAppearance::Transparent
    );
    assert!(!options.is_movable);
    assert!(!options.is_resizable);
    assert!(!options.is_minimizable);
    assert!(!options.focus);
    assert!(!options.show);
    assert_eq!(options.inactive_frame_interval, None);
}

#[gpui::test]
fn a_popup_opens_the_launcher_as_before(cx: &mut TestAppContext) {
    let options = cx.update(|cx| Launcher::options(&(), cx));
    assert_launcher_options_of_a_popup(&window_options(options, &OverlayCreation::Popup));
}

#[gpui::test]
fn a_dialog_opens_shown_and_focused_and_keeps_the_launchers_own_options(cx: &mut TestAppContext) {
    let base = cx.update(|cx| Launcher::options(&(), cx));
    let base_bounds = base.window_bounds;
    let options = window_options(base, &OverlayCreation::Dialog);
    assert_eq!(options.kind, WindowKind::Dialog);
    assert!(options.focus);
    assert!(options.show);
    // The launcher draws its own frame and asks the window manager for none.
    assert_eq!(options.window_decorations, Some(WindowDecorations::Client));
    assert_eq!(options.window_bounds, base_bounds);
    assert!(options.titlebar.is_none());
    assert_eq!(
        options.window_background,
        WindowBackgroundAppearance::Transparent
    );
    assert!(!options.is_movable);
    assert!(!options.is_resizable);
}

#[gpui::test]
fn resize_to_sizes_the_window_and_done_leaves_it(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    let before = window.update(|window, _| window.bounds().size);

    window.update(|window, _| apply(Placed::Done, window));
    assert_eq!(window.update(|window, _| window.bounds().size), before);

    window.update(|window, _| {
        apply(
            Placed::ResizeTo {
                width: 620.0,
                height: 410.0,
            },
            window,
        );
    });
    assert_eq!(
        window.update(|window, _| window.bounds().size),
        size(px(620.), px(410.))
    );
}

/// GPUI's test window is on the test display, 1920 by 1080 at the origin.
#[gpui::test]
fn the_display_bounds_are_those_of_the_windows_display(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    assert_eq!(
        window.update(|window, cx| display_bounds(window, cx)),
        Some(Rect::new(0.0, 0.0, 1920.0, 1080.0))
    );
}
