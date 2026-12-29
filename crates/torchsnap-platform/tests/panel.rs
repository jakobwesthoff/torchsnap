// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every method of the macOS window services (`MacPanelOverlay`,
//! `MacAuxiliaryWindow`, `MacAppActivation`, `MacScreens`) on real AppKit
//! objects.
//!
//! AppKit only lets the main thread create and touch windows, and the
//! libtest harness runs every test on a worker thread. This file has its
//! own `main` (`harness = false`), so its checks run on the process's main
//! thread. libtest's `#[ignore]` does not exist without the harness, so
//! `main` below is a small runner that gives the checks the same shape:
//! a name filter, `--skip`, `--ignored` and `--include-ignored`, and it
//! accepts and drops every other libtest flag `cargo test` may pass.
//!
//! The automatic checks never show a window: they create windows, never
//! order one in, and assert after every call that nothing became visible
//! or key. The manual checks (`--ignored`) do put something on screen or
//! change what the Dock shows, so they additionally need
//! `TORCHSNAP_MANUAL_WINDOW=1` in the environment.

/// Prints one line. The workspace bans `println!` (ADR 0033); a test
/// binary without a harness has no other way to report its results.
#[cfg(target_os = "macos")]
macro_rules! say {
    ($($arg:tt)*) => {{
        use std::io::Write;
        writeln!(std::io::stdout(), $($arg)*).expect("stdout is open")
    }};
}

#[cfg(target_os = "macos")]
mod checks {
    use std::ffi::c_void;
    use std::ptr::NonNull;
    use std::time::{Duration, Instant};

    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2::runtime::NSObjectProtocol;
    use objc2::sel;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSScreen,
        NSView, NSWindow, NSWindowAnimationBehavior, NSWindowButton, NSWindowCollectionBehavior,
        NSWindowStyleMask,
    };
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
    use raw_window_handle::{AppKitWindowHandle, RawWindowHandle, WebWindowHandle};
    use torchsnap_platform::macos::activation::MacAppActivation;
    use torchsnap_platform::macos::overlay::MacPanelOverlay;
    use torchsnap_platform::macos::screens::MacScreens;
    use torchsnap_platform::macos::window::MacAuxiliaryWindow;
    use torchsnap_platform::{
        AppActivation, AuxiliaryWindow, OverlayWindow, Placed, PlatformError, Rect, Screens,
    };

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
    }

    pub struct Check {
        pub name: &'static str,
        pub run: fn(MainThreadMarker),
        /// Why the check cannot run unattended; `None` for an automatic one.
        pub manual: Option<&'static str>,
    }

    pub const CHECKS: &[Check] = &[
        Check {
            name: "prepare_sets_shadow_animation_and_deactivation",
            run: prepare_sets_shadow_animation_and_deactivation,
            manual: None,
        },
        Check {
            name: "prepare_hides_the_three_standard_buttons",
            run: prepare_hides_the_three_standard_buttons,
            manual: None,
        },
        Check {
            name: "prepare_accepts_a_window_without_buttons",
            run: prepare_accepts_a_window_without_buttons,
            manual: None,
        },
        Check {
            name: "set_collection_behavior_sets_both_flags",
            run: set_collection_behavior_sets_both_flags,
            manual: None,
        },
        Check {
            name: "place_round_trips_the_frame",
            run: place_round_trips_the_frame,
            manual: None,
        },
        Check {
            name: "set_close_enabled_toggles_only_the_close_button",
            run: set_close_enabled_toggles_only_the_close_button,
            manual: None,
        },
        Check {
            name: "set_close_enabled_accepts_a_window_without_buttons",
            run: set_close_enabled_accepts_a_window_without_buttons,
            manual: None,
        },
        Check {
            name: "set_regular_activation_false_selects_accessory",
            run: set_regular_activation_false_selects_accessory,
            manual: None,
        },
        Check {
            name: "a_handle_that_is_not_appkit_is_refused",
            run: a_handle_that_is_not_appkit_is_refused,
            manual: None,
        },
        Check {
            name: "a_view_without_a_window_is_refused",
            run: a_view_without_a_window_is_refused,
            manual: None,
        },
        Check {
            name: "screens_match_the_displays",
            run: screens_match_the_displays,
            manual: None,
        },
        Check {
            name: "main_screen_scale_matches_the_main_screen",
            run: main_screen_scale_matches_the_main_screen,
            manual: None,
        },
        Check {
            name: "cursor_lies_on_a_screen",
            run: cursor_lies_on_a_screen,
            manual: None,
        },
        Check {
            name: "work_area_is_the_visible_frame_of_the_cursor_screen",
            run: work_area_is_the_visible_frame_of_the_cursor_screen,
            manual: None,
        },
        Check {
            name: "deactivate_app_returns_on_an_inactive_app",
            run: deactivate_app_returns_on_an_inactive_app,
            manual: None,
        },
        Check {
            name: "show_unhides_a_hidden_app_without_activating_it",
            run: show_unhides_a_hidden_app_without_activating_it,
            manual: None,
        },
        Check {
            name: "show_leaves_a_visible_app_visible_and_inactive",
            run: show_leaves_a_visible_app_visible_and_inactive,
            manual: None,
        },
        Check {
            name: "app_is_active_reads_the_application",
            run: app_is_active_reads_the_application,
            manual: None,
        },
        Check {
            name: "show_orders_front_and_leaves_the_app_visible_and_inactive",
            run: show_orders_front_and_leaves_the_app_visible_and_inactive,
            manual: Some("orders a window front on screen"),
        },
        Check {
            name: "set_regular_activation_true_selects_regular",
            run: set_regular_activation_true_selects_regular,
            manual: Some("the Regular policy shows a Dock icon"),
        },
    ];

    // =========================================================
    // Helpers
    // =========================================================

    /// A window like GPUI's pop-up: borderless, created hidden. A
    /// borderless window has no standard window buttons.
    fn borderless_window(mtm: MainThreadMarker) -> Retained<NSWindow> {
        window_with_style(mtm, NSWindowStyleMask::Borderless)
    }

    /// A window with title bar, so AppKit creates the close, miniaturize
    /// and zoom buttons. Still never ordered in.
    fn titled_window(mtm: MainThreadMarker) -> Retained<NSWindow> {
        window_with_style(
            mtm,
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable,
        )
    }

    fn window_with_style(mtm: MainThreadMarker, style: NSWindowStyleMask) -> Retained<NSWindow> {
        // A window needs the shared application to exist.
        NSApplication::sharedApplication(mtm);
        // SAFETY: the arguments are valid for this initializer and the
        // call runs on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 200.0)),
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        assert_offscreen(mtm, &window, "right after creation");
        window
    }

    fn handle_of_view(view: &NSView) -> RawWindowHandle {
        RawWindowHandle::AppKit(AppKitWindowHandle::new(
            NonNull::new(std::ptr::from_ref(view).cast_mut().cast::<c_void>())
                .expect("a reference is not null"),
        ))
    }

    /// The handle GPUI hands out: the window's content view. The view
    /// lives as long as its window, which the caller keeps alive for the
    /// whole check.
    fn handle_of(window: &NSWindow) -> RawWindowHandle {
        let view = window.contentView().expect("a window has a content view");
        handle_of_view(&view)
    }

    /// The hard limit of this file: no window is shown, key or main.
    fn assert_offscreen(mtm: MainThreadMarker, window: &NSWindow, when: &str) {
        assert!(!window.isVisible(), "the window is visible {when}");
        assert!(!window.isKeyWindow(), "the window is key {when}");
        assert!(
            NSApplication::sharedApplication(mtm).keyWindow().is_none(),
            "the app has a key window {when}"
        );
    }

    /// `(hidden, enabled)` of one standard button.
    fn button_state(window: &NSWindow, which: NSWindowButton) -> (bool, bool) {
        let button = window
            .standardWindowButton(which)
            .expect("a titled window has this button");
        (button.isHidden(), button.isEnabled())
    }

    // =========================================================
    // prepare
    // =========================================================

    fn prepare_sets_shadow_animation_and_deactivation(mtm: MainThreadMarker) {
        // AppKit gives such a window its default open and close animation.
        let window = borderless_window(mtm);
        // A new borderless window has no shadow and does not hide on
        // deactivation by itself, so both are turned on first. Otherwise
        // the assertions below would pass without `prepare`.
        window.setHasShadow(true);
        window.setHidesOnDeactivate(true);
        assert_ne!(
            window.animationBehavior(),
            NSWindowAnimationBehavior::None,
            "a new window starts with AppKit's window animation"
        );
        let handle = handle_of(&window);

        MacPanelOverlay::new(mtm)
            .prepare(handle)
            .expect("a window with a view can be prepared");

        // The default animation fades the launcher out for about 170 ms
        // after the window is closed, which is how long it takes to leave
        // the screen.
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
        assert_offscreen(mtm, &window, "after prepare");
    }

    fn prepare_hides_the_three_standard_buttons(mtm: MainThreadMarker) {
        let window = titled_window(mtm);
        let handle = handle_of(&window);
        let buttons = [
            ("close", NSWindowButton::CloseButton),
            ("miniaturize", NSWindowButton::MiniaturizeButton),
            ("zoom", NSWindowButton::ZoomButton),
        ];
        // Without this the checks below would pass on a window that never
        // showed its buttons.
        for (name, which) in buttons {
            let (hidden, _) = button_state(&window, which);
            assert!(!hidden, "the {name} button starts visible");
        }

        MacPanelOverlay::new(mtm)
            .prepare(handle)
            .expect("a window with a view can be prepared");

        for (name, which) in buttons {
            let (hidden, _) = button_state(&window, which);
            assert!(hidden, "the {name} button is hidden by prepare");
        }
        assert_offscreen(mtm, &window, "after prepare");
    }

    fn prepare_accepts_a_window_without_buttons(mtm: MainThreadMarker) {
        let window = borderless_window(mtm);
        assert!(
            window
                .standardWindowButton(NSWindowButton::CloseButton)
                .is_none(),
            "a borderless window has no close button"
        );
        MacPanelOverlay::new(mtm)
            .prepare(handle_of(&window))
            .expect("a window without buttons can be prepared");
    }

    // =========================================================
    // set_collection_behavior
    // =========================================================

    fn set_collection_behavior_sets_both_flags(mtm: MainThreadMarker) {
        let window = borderless_window(mtm);
        let before = window.collectionBehavior();
        assert!(
            !before.contains(NSWindowCollectionBehavior::MoveToActiveSpace),
            "a new window does not follow the user between Spaces"
        );
        assert!(
            !before.contains(NSWindowCollectionBehavior::FullScreenPrimary),
            "a new borderless window cannot go full screen"
        );

        MacAuxiliaryWindow::new(mtm)
            .set_collection_behavior(handle_of(&window))
            .expect("a window with a view takes a collection behaviour");

        let after = window.collectionBehavior();
        assert!(
            after.contains(NSWindowCollectionBehavior::MoveToActiveSpace),
            "the window opens on the Space the user is on"
        );
        assert!(
            after.contains(NSWindowCollectionBehavior::FullScreenPrimary),
            "the window can go full screen with its own Space"
        );
        assert_offscreen(mtm, &window, "after set_collection_behavior");
    }

    // =========================================================
    // place
    // =========================================================

    fn place_round_trips_the_frame(mtm: MainThreadMarker) {
        let window = borderless_window(mtm);
        let platform = MacPanelOverlay::new(mtm);
        // Distinct values for every component, so a swapped pair or a
        // flipped axis changes the result. The second frame lies left of
        // and below the primary screen's origin, where a secondary display
        // can be.
        for expected in [
            Rect::new(120.0, 340.0, 410.0, 230.0),
            Rect::new(-1800.0, -250.0, 640.0, 360.0),
        ] {
            let placed = platform
                .place(handle_of(&window), expected)
                .expect("a window with a view takes a frame");
            assert_eq!(placed, Placed::Done, "AppKit moves and sizes the window");
            let frame = window.frame();
            let actual = Rect::new(
                frame.origin.x,
                frame.origin.y,
                frame.size.width,
                frame.size.height,
            );
            assert_eq!(
                actual, expected,
                "the frame is set in global coordinates, unchanged"
            );
            assert_offscreen(mtm, &window, "after place");
        }
    }

    // =========================================================
    // set_close_enabled
    // =========================================================

    fn set_close_enabled_toggles_only_the_close_button(mtm: MainThreadMarker) {
        let window = titled_window(mtm);
        let platform = MacAuxiliaryWindow::new(mtm);
        let handle = handle_of(&window);
        let all_enabled = |when: &str| {
            for which in [
                NSWindowButton::CloseButton,
                NSWindowButton::MiniaturizeButton,
                NSWindowButton::ZoomButton,
            ] {
                let (_, enabled) = button_state(&window, which);
                assert!(enabled, "every button is enabled {when}");
            }
        };
        all_enabled("before the call");

        platform
            .set_close_enabled(handle, false)
            .expect("a window with a view takes the close state");
        assert!(
            !button_state(&window, NSWindowButton::CloseButton).1,
            "the close button is disabled"
        );
        assert!(
            button_state(&window, NSWindowButton::MiniaturizeButton).1,
            "the miniaturize button stays enabled"
        );
        assert!(
            button_state(&window, NSWindowButton::ZoomButton).1,
            "the zoom button stays enabled"
        );

        platform
            .set_close_enabled(handle, true)
            .expect("a window with a view takes the close state");
        all_enabled("after enabling again");
        assert_offscreen(mtm, &window, "after set_close_enabled");
    }

    fn set_close_enabled_accepts_a_window_without_buttons(mtm: MainThreadMarker) {
        let window = borderless_window(mtm);
        assert!(
            window
                .standardWindowButton(NSWindowButton::CloseButton)
                .is_none(),
            "a borderless window has no close button"
        );
        MacAuxiliaryWindow::new(mtm)
            .set_close_enabled(handle_of(&window), false)
            .expect("a window without buttons accepts the call");
    }

    // =========================================================
    // set_regular_activation
    // =========================================================

    /// How long the Accessory check waits for the policy to read back.
    /// Under load, with many test processes starting at once in a GUI
    /// session, macOS applies the switch a little later: in 2,000
    /// parallel runs (2026-12-09) 39 read back Prohibited at first and
    /// Accessory after at most 33 ms. The wait turns the main run loop, so a
    /// late switch passes and one that never lands still fails.
    const POLICY_SETTLE: Duration = Duration::from_secs(1);

    fn set_regular_activation_false_selects_accessory(mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        let start = app.activationPolicy();
        // Start from a policy that is not Accessory, so the call has
        // something to change. A command-line process starts as
        // Prohibited.
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        assert_ne!(
            app.activationPolicy(),
            NSApplicationActivationPolicy::Accessory,
            "the check needs a policy other than Accessory to start from"
        );

        MacAppActivation::new(mtm).set_regular_activation(false);

        let called = Instant::now();
        let mut after = app.activationPolicy();
        while after != NSApplicationActivationPolicy::Accessory && called.elapsed() < POLICY_SETTLE
        {
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01));
            after = app.activationPolicy();
        }
        app.setActivationPolicy(start);
        assert_eq!(
            after,
            NSApplicationActivationPolicy::Accessory,
            "no Dock icon and no Cmd+Tab entry"
        );
    }

    fn set_regular_activation_true_selects_regular(mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        let start = app.activationPolicy();
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

        MacAppActivation::new(mtm).set_regular_activation(true);

        let after = app.activationPolicy();
        app.setActivationPolicy(start);
        assert_eq!(
            after,
            NSApplicationActivationPolicy::Regular,
            "Dock icon and Cmd+Tab entry"
        );
    }

    // =========================================================
    // ns_window errors
    // =========================================================

    /// Calls every method that takes a handle with `handle` and checks
    /// that each fails with `cause`, naming its own operation.
    fn assert_every_handle_method_fails(
        mtm: MainThreadMarker,
        handle: RawWindowHandle,
        cause: &str,
    ) {
        let overlay = MacPanelOverlay::new(mtm);
        let auxiliary = MacAuxiliaryWindow::new(mtm);
        let results = [
            ("OverlayWindow::prepare", overlay.prepare(handle)),
            (
                "OverlayWindow::place",
                overlay
                    .place(handle, Rect::new(0.0, 0.0, 10.0, 10.0))
                    .map(|_| ()),
            ),
            ("OverlayWindow::show", overlay.show(handle)),
            (
                "AuxiliaryWindow::set_collection_behavior",
                auxiliary.set_collection_behavior(handle),
            ),
            (
                "AuxiliaryWindow::set_close_enabled",
                auxiliary.set_close_enabled(handle, false),
            ),
        ];
        for (expected, result) in results {
            match result {
                Err(PlatformError::Failed { operation, source }) => {
                    assert_eq!(operation, expected, "the error names its operation");
                    assert_eq!(source.to_string(), cause, "{expected} reports the cause");
                }
                other => panic!("{expected} must fail with `Failed`, got {other:?}"),
            }
        }
    }

    fn a_handle_that_is_not_appkit_is_refused(mtm: MainThreadMarker) {
        assert_every_handle_method_fails(
            mtm,
            RawWindowHandle::Web(WebWindowHandle::new(1)),
            "not an AppKit window handle",
        );
    }

    fn a_view_without_a_window_is_refused(mtm: MainThreadMarker) {
        let view = NSView::initWithFrame(
            mtm.alloc(),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(10.0, 10.0)),
        );
        assert!(view.window().is_none(), "the view is detached");
        assert_every_handle_method_fails(mtm, handle_of_view(&view), "the view has no window");
    }

    // =========================================================
    // Screens, scale and cursor
    // =========================================================

    fn rect_of(frame: NSRect) -> Rect {
        Rect::new(
            frame.origin.x,
            frame.origin.y,
            frame.size.width,
            frame.size.height,
        )
    }

    fn screens_match_the_displays(mtm: MainThreadMarker) {
        let reported = MacScreens::new(mtm).screens();
        let appkit = NSScreen::screens(mtm);
        if appkit.is_empty() {
            say!("    no display attached, nothing to compare");
            assert!(reported.is_empty(), "no display, no screens");
            return;
        }
        assert_eq!(reported.len(), appkit.len(), "one entry per NSScreen");

        for (screen, native) in reported.iter().zip(appkit.iter()) {
            assert_eq!(
                screen.frame,
                rect_of(native.frame()),
                "the frame is the screen's frame"
            );
            assert_eq!(
                screen.work_area,
                rect_of(native.visibleFrame()),
                "the work area is the screen's visible frame"
            );
            assert_eq!(screen.scale, native.backingScaleFactor());
            assert!(screen.frame.width > 0.0 && screen.frame.height > 0.0);
            assert!(screen.scale >= 1.0);
            let (frame, work) = (screen.frame, screen.work_area);
            assert!(
                work.x >= frame.x
                    && work.y >= frame.y
                    && work.x + work.width <= frame.x + frame.width
                    && work.y + work.height <= frame.y + frame.height,
                "the work area lies inside the frame"
            );
        }

        let primary = &reported[0];
        // SAFETY: CGMainDisplayID takes no arguments and has no
        // preconditions.
        let main_display = unsafe { CGMainDisplayID() };
        assert_eq!(
            primary.display_id, main_display,
            "the first screen is the primary display, named by its CoreGraphics id"
        );
        assert_eq!(
            (primary.frame.x, primary.frame.y),
            (0.0, 0.0),
            "the primary screen's frame starts at the global origin"
        );
        let mut ids: Vec<u32> = reported.iter().map(|screen| screen.display_id).collect();
        assert!(
            ids.iter().all(|id| *id != 0),
            "every screen has a display id"
        );
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), reported.len(), "display ids are unique");
    }

    fn main_screen_scale_matches_the_main_screen(mtm: MainThreadMarker) {
        let expected = NSScreen::mainScreen(mtm).map_or(2.0, |screen| screen.backingScaleFactor());
        assert_eq!(MacScreens::new(mtm).main_screen_scale(), expected);
    }

    fn cursor_lies_on_a_screen(mtm: MainThreadMarker) {
        let screens = MacScreens::new(mtm).screens();
        if screens.is_empty() {
            say!("    no display attached, no cursor position to check");
            return;
        }
        let (x, y) = MacScreens::new(mtm).cursor();
        let direct = NSEvent::mouseLocation();
        // The mouse may move between the two reads, so only the range is
        // compared.
        let on_a_screen = |x: f64, y: f64| {
            screens.iter().any(|screen| {
                x >= screen.frame.x
                    && x <= screen.frame.x + screen.frame.width
                    && y >= screen.frame.y
                    && y <= screen.frame.y + screen.frame.height
            })
        };
        assert!(on_a_screen(x, y), "the cursor ({x}, {y}) is on a screen");
        assert!(
            on_a_screen(direct.x, direct.y),
            "AppKit's own cursor position is on a screen"
        );
    }

    /// The display GPUI reports for the window plays no part, so one that
    /// no screen has is passed in.
    fn work_area_is_the_visible_frame_of_the_cursor_screen(mtm: MainThreadMarker) {
        let screens = NSScreen::screens(mtm);
        let reported = Rect::new(-9000.0, -9000.0, 100.0, 100.0);
        let cursor = NSEvent::mouseLocation();
        let under_cursor = screens.iter().find(|screen| {
            let frame = rect_of(screen.frame());
            (frame.x..frame.x + frame.width).contains(&cursor.x)
                && (frame.y..frame.y + frame.height).contains(&cursor.y)
        });
        let expected = under_cursor
            .or_else(|| screens.firstObject())
            .map(|screen| rect_of(screen.visibleFrame()));

        assert_eq!(
            MacPanelOverlay::new(mtm).work_area(Some(reported)),
            expected
        );
    }

    // =========================================================
    // deactivate_app, show
    // =========================================================

    /// Only the call itself can be checked unattended: an inactive app has
    /// nothing to give up, and activating the app would take focus from
    /// whoever is typing.
    fn deactivate_app_returns_on_an_inactive_app(mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        assert!(
            app.respondsToSelector(sel!(deactivate)),
            "this macOS has `deactivate`, so the version guard lets the call through"
        );
        MacAppActivation::new(mtm).deactivate_app();
        assert!(!app.isActive(), "an inactive app stays inactive");
    }

    /// `show` unhides the app before it looks at the handle, so a refused
    /// handle runs the unhiding without ordering a window in. The test
    /// process has no window on screen, so nobody sees it hide.
    fn show_unhides_a_hidden_app_without_activating_it(mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        // AppKit hides and unhides in the run loop, not in the call.
        let becomes = |hidden: bool| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while app.isHidden() != hidden && Instant::now() < deadline {
                NSRunLoop::currentRunLoop()
                    .runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01));
            }
            app.isHidden() == hidden
        };
        app.hide(None);
        assert!(becomes(true), "the test process hides");

        let refused = MacPanelOverlay::new(mtm).show(RawWindowHandle::Web(WebWindowHandle::new(1)));

        assert!(refused.is_err(), "a web handle is not an AppKit window");
        assert!(becomes(false), "the app is unhidden");
        assert!(!app.isActive(), "unhiding does not activate the app");
    }

    fn show_leaves_a_visible_app_visible_and_inactive(mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        assert!(!app.isHidden(), "the test process starts visible");

        let refused = MacPanelOverlay::new(mtm).show(RawWindowHandle::Web(WebWindowHandle::new(1)));

        assert!(refused.is_err(), "a web handle is not an AppKit window");
        assert!(!app.isHidden(), "a visible app stays visible");
        assert!(!app.isActive(), "unhiding does not activate the app");
    }

    fn app_is_active_reads_the_application(mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        assert_eq!(MacAppActivation::new(mtm).app_is_active(), app.isActive());
    }

    /// Puts a window on screen. Orders it out again on every path.
    fn show_orders_front_and_leaves_the_app_visible_and_inactive(mtm: MainThreadMarker) {
        struct OrderOut(Retained<NSWindow>);
        impl Drop for OrderOut {
            fn drop(&mut self) {
                self.0.orderOut(None);
            }
        }

        let app = NSApplication::sharedApplication(mtm);
        assert!(!app.isHidden(), "the test process starts visible");
        let window = OrderOut(borderless_window(mtm));
        MacPanelOverlay::new(mtm)
            .show(handle_of(&window.0))
            .expect("a window with a view can be shown");
        assert!(window.0.isVisible(), "the window is ordered front");
        assert!(!app.isHidden(), "a visible app stays visible");
        assert!(
            !app.isActive(),
            "showing the window does not activate the app"
        );
    }
}

// =========================================================
// Runner
// =========================================================

#[cfg(target_os = "macos")]
mod harness;

#[cfg(target_os = "macos")]
fn main() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use objc2::MainThreadMarker;

    let args = harness::Args::parse();
    if args.list {
        args.print_list(
            checks::CHECKS
                .iter()
                .map(|check| (check.name, check.manual.is_some())),
        );
        return;
    }

    let mtm = MainThreadMarker::new().expect("a harness-less test runs on the main thread");

    let manual_allowed = std::env::var("TORCHSNAP_MANUAL_WINDOW").is_ok_and(|value| value == "1");
    let mut failed = Vec::new();
    let mut ran = 0;
    for check in checks::CHECKS {
        if !args.selects(check.name) {
            continue;
        }
        let wanted = match check.manual {
            None => !args.ignored_only,
            Some(_) => args.ignored_only || args.include_ignored,
        };
        if !wanted {
            say!("test {} ... ignored", check.name);
            continue;
        }
        if let Some(reason) = check.manual
            && !manual_allowed
        {
            say!(
                "test {} ... skipped ({reason}; set TORCHSNAP_MANUAL_WINDOW=1)",
                check.name
            );
            continue;
        }
        ran += 1;
        match catch_unwind(AssertUnwindSafe(|| (check.run)(mtm))) {
            Ok(()) => say!("test {} ... ok", check.name),
            Err(_) => {
                say!("test {} ... FAILED", check.name);
                failed.push(check.name);
            }
        }
    }

    say!("\nran {ran} checks, {} failed", failed.len());
    if !failed.is_empty() {
        say!("failures: {failed:?}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
