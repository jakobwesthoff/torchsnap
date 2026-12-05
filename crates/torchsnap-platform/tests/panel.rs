// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `NativeWindow::prepare_panel` on a real `NSWindow`.
//!
//! AppKit only lets the main thread create and touch windows, and the
//! libtest harness runs every test on a worker thread. This file has its
//! own `main` (`harness = false`), so its checks run on the process's main
//! thread. The window is never ordered in, so nothing appears on screen.

#[cfg(target_os = "macos")]
fn main() {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2_app_kit::{
        NSApplication, NSBackingStoreType, NSWindow, NSWindowAnimationBehavior, NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use raw_window_handle::{AppKitWindowHandle, RawWindowHandle};
    use torchsnap_platform::NativeWindow;
    use torchsnap_platform::macos::window::MacWindow;

    let mtm = MainThreadMarker::new().expect("a harness-less test runs on the main thread");
    // A window needs the shared application to exist.
    NSApplication::sharedApplication(mtm);

    // A window like GPUI's: borderless pop-up, created hidden. AppKit gives
    // such a window its default open and close animation.
    let window: Retained<NSWindow> = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 200.0)),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    let view = window.contentView().expect("a window has a content view");
    let handle = RawWindowHandle::AppKit(AppKitWindowHandle::new(
        NonNull::new(Retained::as_ptr(&view).cast_mut().cast::<c_void>())
            .expect("a retained view is not null"),
    ));

    MacWindow::new(mtm)
        .prepare_panel(handle)
        .expect("a window with a view can be prepared");

    // The default animation fades the launcher out for about 170 ms after
    // the window is closed, which is how long it takes to leave the screen.
    assert_eq!(
        window.animationBehavior(),
        NSWindowAnimationBehavior::None,
        "a panel appears and disappears without AppKit's window animation"
    );
    assert!(!window.hasShadow(), "the card draws its own shadow");
    assert!(
        !window.hidesOnDeactivate(),
        "the launcher closes itself when it loses focus"
    );
}

#[cfg(not(target_os = "macos"))]
fn main() {}
