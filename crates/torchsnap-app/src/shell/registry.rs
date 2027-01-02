// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The windows that exist, at most one per [`WindowId`], and the one place
//! that removes a window.
//!
//! Each window module registers itself in its `init` (`register::<W>`),
//! so the tray, the host adapter and the control channel open windows by
//! [`OpenRequest`] without knowing their types. Every window exists only
//! while shown: closing removes it, which frees its GPU resources.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Global, Task, Window, WindowHandle,
    WindowOptions,
};
use torchsnap_base::error::Chain;
use torchsnap_control::handler::ControlError;
use torchsnap_control::host::{EntryTarget, RunReport, StatusReport, WindowInfo};
use torchsnap_control::snapshot::LauncherSnapshot;

use torchsnap_platform::{MainThreadPlatform, OverlayCreation, RawWindowHandle, Rect};
use torchsnap_ui::theme;

use super::fade;
use super::overlay;
use super::present;
use super::spec::{FadeSpec, OpenRequest, Presentation, ShellError, WindowId, WindowSpec};

type Opener = Rc<dyn Fn(OpenRequest, &mut App) -> Result<(), ShellError>>;
type MayClose = Rc<dyn Fn(AnyWindowHandle, &mut App) -> bool>;
type BeforeFadeOut = Rc<dyn Fn(AnyWindowHandle, &mut App) -> Duration>;
type BeforeRemove = Rc<dyn Fn(AnyWindowHandle, &mut App)>;
type Snapshotter = Rc<dyn Fn(AnyWindowHandle, &mut App) -> Option<serde_json::Value>>;
/// Called once with the outcome of an open.
type Waiter = Box<dyn FnOnce(&Result<(), ShellError>, &mut App)>;

struct Registered {
    open: Opener,
    may_close: Option<MayClose>,
    snapshot: Option<Snapshotter>,
    before_fade_out: Option<BeforeFadeOut>,
    before_remove: Option<BeforeRemove>,
    fade: Option<FadeSpec>,
}

/// A window that fades out and is removed when its timer ends. It is
/// not in `open` meanwhile, so everything that asks what is open sees
/// the window as gone while GPUI still draws it. Opening the window again
/// removes this one at once and builds a new window.
struct Closing {
    handle: AnyWindowHandle,
    /// Dropping the task cancels the timer.
    timer: Task<()>,
}

/// A screenshot that waits for a fade-in to end.
type ScreenshotWaiter = Box<dyn FnOnce(&mut App)>;

/// A window whose fade-in is running. A screenshot asked for meanwhile
/// would catch the window part transparent, so it waits in `waiters` for
/// the timer, which ends with the fade-in.
struct FadingIn {
    /// Dropping the task cancels the timer.
    timer: Task<()>,
    waiters: Vec<ScreenshotWaiter>,
}

/// A window GPUI has not created yet, or whose presentation has not run.
struct Opening {
    /// The continuation. Dropping it stops a continuation that has not
    /// taken its entry yet.
    task: Task<()>,
    /// Takes GPUI's creation task out of its slot and drops it.
    cancel: Box<dyn FnOnce()>,
    /// The latest request that came in meanwhile.
    latest: Option<OpenRequest>,
    waiters: Vec<Waiter>,
}

/// The launcher's controls for callers that cannot import the launcher
/// window: the control channel and the host. The launcher registers them
/// in its `init`.
#[derive(Clone, Copy)]
pub struct LauncherControl {
    pub show: fn(&mut App),
    pub hide: fn(&mut App),
    pub toggle: fn(&mut App),
    pub dismiss: fn(&mut App),
    pub set_query: fn(String, &mut App),
    pub press_key: fn(&str, &mut App) -> Result<(), ControlError>,
    pub select: fn(&EntryTarget, &mut App) -> Result<(), ControlError>,
    /// The task ends when the action has, or when a question waits.
    pub run: fn(&EntryTarget, &str, &mut App) -> Task<Result<RunReport, ControlError>>,
    pub status: fn(&mut App) -> StatusReport,
    pub snapshot: fn(&mut App) -> LauncherSnapshot,
}

#[derive(Default)]
struct Registry {
    windows: BTreeMap<WindowId, Registered>,
    open: BTreeMap<WindowId, AnyWindowHandle>,
    closing: BTreeMap<WindowId, Closing>,
    fading_in: BTreeMap<WindowId, FadingIn>,
    /// Per id at most one; it overlaps with `open` only between the
    /// creation and its continuation, which is queued right behind it.
    opening: BTreeMap<WindowId, Opening>,
    launcher: Option<LauncherControl>,
    /// A show asked for before the launcher registered. Any number of
    /// early shows are one, since the launcher is either shown or not.
    show_when_registered: bool,
    /// How many times each window was created.
    created: BTreeMap<WindowId, u64>,
    /// The window each `created` count last counted, so a window counts
    /// once however many times it is shown.
    counted: BTreeMap<WindowId, AnyWindowHandle>,
    /// How many times each window was put on screen. For the launcher this
    /// is how often it was shown.
    shown: BTreeMap<WindowId, u64>,
    /// `on_window_closed` is subscribed once, by the first registration.
    watching_closes: bool,
}

impl Global for Registry {}

fn registry(cx: &mut App) -> &mut Registry {
    cx.default_global::<Registry>()
}

/// Drops the entry of a window GPUI closed by itself (the native close
/// button, a quit), so `is_open` does not outlive the window. The entry
/// goes by the closed window's id: a window that is being built is in no
/// list of GPUI's yet, and a close during its build must leave it.
fn watch_closes(cx: &mut App) {
    if std::mem::replace(&mut registry(cx).watching_closes, true) {
        return;
    }
    cx.on_window_closed(|cx, closed| {
        registry(cx)
            .open
            .retain(|_, handle| handle.window_id() != closed);
        let gone: Vec<WindowId> = registry(cx)
            .closing
            .iter()
            .filter(|(_, closing)| closing.handle.window_id() == closed)
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            finish_close(id, End::WindowGone, cx);
        }
    })
    .detach();
}

// =========================================================
// Registration
// =========================================================

/// Registers `W` so [`open`] can open it.
pub fn register<W: WindowSpec>(cx: &mut App) {
    watch_closes(cx);
    let open: Opener = Rc::new(open_spec::<W>);
    let may_close: MayClose = Rc::new(|handle, cx| {
        handle
            .downcast::<W>()
            .and_then(|handle| handle.read(cx).ok().map(|view| view.may_close(cx)))
            .unwrap_or(true)
    });
    let snapshot: Snapshotter = Rc::new(|handle, cx| {
        handle
            .downcast::<W>()?
            .update(cx, |view, window, cx| view.snapshot_in_window(window, cx))
            .ok()
    });
    let before_fade_out: BeforeFadeOut = Rc::new(|handle, cx| {
        handle
            .downcast::<W>()
            .and_then(|handle| {
                handle
                    .update(cx, |view, _, cx| view.before_fade_out(cx))
                    .ok()
            })
            .unwrap_or_default()
    });
    let before_remove: BeforeRemove = Rc::new(|handle, cx| {
        if let Some(handle) = handle.downcast::<W>() {
            torchsnap_ui::released::ignore_released(
                handle.update(cx, |view, _, cx| view.before_remove(cx)),
            );
        }
    });
    registry(cx).windows.insert(
        W::ID,
        Registered {
            open,
            may_close: Some(may_close),
            snapshot: Some(snapshot),
            before_fade_out: Some(before_fade_out),
            before_remove: Some(before_remove),
            fade: W::FADE,
        },
    );
}

/// Gives a window the app id a Linux desktop matches against the desktop
/// file `app.torchsnap.desktop`: Wayland compositors take it as the
/// window's app id (taskbar icon, startup notification) and X11 window
/// managers as `WM_CLASS`. macOS has no such property.
fn with_app_id(mut options: WindowOptions) -> WindowOptions {
    if cfg!(target_os = "linux") {
        options.app_id = Some(crate::adapters::core::APP_IDENTIFIER.to_owned());
    }
    options
}

/// Registers a window that opens itself through `open` rather than as a
/// [`WindowSpec`], for tests that need no window of their own.
#[cfg(test)]
pub fn register_opener(
    id: WindowId,
    open: impl Fn(OpenRequest, &mut App) -> Result<(), ShellError> + 'static,
    cx: &mut App,
) {
    watch_closes(cx);
    registry(cx).windows.insert(
        id,
        Registered {
            open: Rc::new(open),
            may_close: None,
            snapshot: None,
            before_fade_out: None,
            before_remove: None,
            fade: None,
        },
    );
}

/// Registers the launcher's controls and runs the show that was asked
/// for before they existed, if any.
pub fn register_launcher_control(control: LauncherControl, cx: &mut App) {
    let registry = registry(cx);
    registry.launcher = Some(control);
    if std::mem::take(&mut registry.show_when_registered) {
        (control.show)(cx);
    }
}

/// Shows the launcher, or remembers the show for the moment it registers.
/// The hotkey and the control channel can fire during start, before the
/// launcher window is registered, and neither should lose the show.
pub fn show_launcher_when_ready(cx: &mut App) {
    match launcher_control(cx) {
        Some(launcher) => (launcher.show)(cx),
        None => registry(cx).show_when_registered = true,
    }
}

pub fn launcher_control(cx: &App) -> Option<LauncherControl> {
    cx.try_global::<Registry>()
        .and_then(|registry| registry.launcher)
}

// =========================================================
// Opening
// =========================================================

/// Opens the window `request` names, or brings the open one forward with
/// the request's parameters.
///
/// GPUI creates a new window on a later turn, so `open` returns once the
/// request is taken; [`open_then`] calls back once the window is shown.
/// A request for a window that is still being created creates no second
/// one: the latest such request is applied to the window once it exists.
/// Errors known at once are returned, a later failure is logged.
pub fn open(request: OpenRequest, cx: &mut App) -> Result<(), ShellError> {
    let id = request.window_id();
    let open = registry(cx)
        .windows
        .get(&id)
        .map(|registered| registered.open.clone())
        .ok_or(ShellError::NotRegistered(id))?;
    let result = open(request, cx);
    if let Err(error) = &result {
        log::warn!(reason:% = Chain(error); "Could not open the window: {}", Chain(error));
    }
    result
}

/// Opens the window `request` names as [`open`] does and calls `done` with
/// the outcome, for a caller that needs the window itself: `done` runs
/// once the window is shown, or with the error that kept it from opening.
pub fn open_then(
    request: OpenRequest,
    done: impl FnOnce(&Result<(), ShellError>, &mut App) + 'static,
    cx: &mut App,
) {
    let id = request.window_id();
    let result = open(request, cx);
    match registry(cx).opening.get_mut(&id) {
        Some(opening) if result.is_ok() => opening.waiters.push(Box::new(done)),
        _ => done(&result, cx),
    }
}

fn open_spec<W: WindowSpec>(request: OpenRequest, cx: &mut App) -> Result<(), ShellError> {
    let params = W::params(request.clone()).ok_or(ShellError::WrongRequest(W::ID))?;
    if let Some(message) = W::unavailable(cx) {
        return Err(ShellError::Unavailable {
            window: W::ID,
            reason: message,
        });
    }
    // The continuation replays the request through `open`, which runs
    // `before_open` then.
    if let Some(opening) = registry(cx).opening.get_mut(&W::ID) {
        opening.latest = Some(request);
        return Ok(());
    }
    W::before_open(cx);
    // A window that is fading out to close is removed at once and replaced
    // by a new one, so at most one window of the kind exists.
    finish_close(W::ID, End::Forced, cx);
    let existing = registry(cx)
        .open
        .get(&W::ID)
        .and_then(|handle| handle.downcast::<W>());
    if let Some(handle) = existing {
        // Reopening consumes the parameters, so a window that went away
        // without the registry noticing is reported, not opened anew.
        let reopened = handle.update(cx, |view, window, cx| {
            view.reopen(params, window, cx);
            if W::PRESENTATION == Presentation::Activate {
                window.activate_window();
            }
        });
        if reopened.is_err() {
            registry(cx).open.remove(&W::ID);
            return Err(ShellError::Gone { window: W::ID });
        }
        if W::PRESENTATION == Presentation::Activate {
            present::activate_app(cx);
        }
        return Ok(());
    }

    let platform = MainThreadPlatform::current();
    let mut options = with_app_id(W::options(&params, cx));
    match W::PRESENTATION {
        Presentation::Activate => {
            let screen = platform
                .as_ref()
                .and_then(|platform| platform.screens.cursor_display());
            present::centre_on(&mut options, screen, cx);
        }
        // Without platform services the panel opens hidden, and the show
        // closes it again, as it finds no overlay to place it.
        Presentation::Panel => {
            let creation = platform
                .as_ref()
                .map_or(OverlayCreation::Popup, |platform| {
                    platform.overlay.creation()
                });
            options = overlay::window_options(options, &creation);
        }
    }
    let build_platform = platform.clone();
    let creation = cx.open_window(options, move |window, cx| {
        // The window is registered in the update that creates it, so
        // no window exists that the registry does not know.
        registry(cx).open.insert(W::ID, window.window_handle());
        // A panel is prepared before its first frame, so it never
        // shows with a title bar.
        match W::PRESENTATION {
            Presentation::Panel => present::prepare_overlay(window, build_platform.as_ref()),
            Presentation::Activate => present::prepare_auxiliary(window, build_platform.as_ref()),
        }
        // Before the first frame, so that frame is already transparent.
        fade::opened::<W>(window, cx);
        follow_appearance(window, cx);
        close_through_the_registry::<W>(window, cx);
        cx.new(|cx| W::build(params, window, cx))
    });
    // GPUI runs its creation task before this continuation, so dropping
    // the continuation alone would not stop the window. A cancel drops the
    // creation task out of the shared slot before it runs.
    let slot = Rc::new(RefCell::new(Some(creation)));
    let cancel = Box::new({
        let slot = slot.clone();
        move || drop(slot.borrow_mut().take())
    });
    let task = cx.spawn(async move |cx| {
        // An empty slot means the open was cancelled; the entry under the
        // id may already belong to a newer open.
        let Some(creation) = slot.borrow_mut().take() else {
            return;
        };
        finish_open::<W>(creation.await, platform, cx);
    });
    registry(cx).opening.insert(
        W::ID,
        Opening {
            task,
            cancel,
            latest: None,
            waiters: Vec::new(),
        },
    );
    Ok(())
}

/// The continuation of an open: presents the created window, applies a
/// request that came in meanwhile and answers the waiters.
fn finish_open<W: WindowSpec>(
    created: gpui::Result<WindowHandle<W>>,
    platform: Option<MainThreadPlatform>,
    cx: &mut AsyncApp,
) {
    let opening = cx
        .update(|cx| registry(cx).opening.remove(&W::ID))
        .expect("the slot was filled, so no cancel_opening removed this entry");
    // Dropping the task would cancel the code that is running it.
    opening.task.detach();

    let outcome = match created {
        Err(error) => Err(ShellError::OpenFailed {
            window: W::ID,
            source: error.into(),
        }),
        Ok(handle) => present_created(handle, platform.as_ref(), cx),
    };

    cx.update(|cx| {
        if let Err(error) = &outcome {
            log::warn!(reason:% = Chain(error); "Could not open the window: {}", Chain(error));
        }
        // The request goes through `open` whatever the outcome: to the
        // open window as its reopen, or as a new open.
        if let Some(latest) = opening.latest {
            torchsnap_base::best_effort::discard(open(latest, cx), "open logs its own failure");
        }
        for waiter in opening.waiters {
            waiter(&outcome, cx);
        }
    });
}

/// Puts a window that GPUI just created on screen and counts it. A
/// window closed since its creation is not shown.
fn present_created<W: WindowSpec>(
    handle: WindowHandle<W>,
    platform: Option<&MainThreadPlatform>,
    cx: &mut AsyncApp,
) -> Result<(), ShellError> {
    if !cx.update(|cx| is_open_window(handle, cx)) {
        return Err(ShellError::NotOpen(W::ID));
    }
    match W::PRESENTATION {
        Presentation::Activate => {
            cx.update(|cx| {
                sync_close_button(W::ID, cx);
                // The window becomes key only once the app is active.
                present::activate_app(cx);
                torchsnap_ui::released::ignore_released(
                    handle.update(cx, |_, window, _| window.activate_window()),
                );
                count_creation(W::ID, handle.into(), cx);
                count_shown(W::ID, cx);
            });
            Ok(())
        }
        Presentation::Panel => show_panel(handle, platform, cx),
    }
}

/// Sends the system's close of the window (the close button the system
/// draws, a close the desktop asks for such as Alt+F4) through [`close`], so
/// `may_close` and the fade apply to it as to every other close. GPUI is
/// told no, and the registry closes the window on a later turn, once
/// GPUI is done with the request.
fn close_through_the_registry<W: WindowSpec>(window: &mut Window, cx: &mut App) {
    window.on_window_should_close(cx, |_, cx| {
        cx.spawn(async |cx| {
            cx.update(|cx| close(W::ID, cx));
        })
        .detach();
        false
    });
}

/// The theme is one for the whole app, so it takes the appearance of each
/// window as it opens and whenever that window's appearance changes. A
/// window opened from the menu bar while no other window is shown would
/// otherwise draw in the appearance the app last saw.
fn follow_appearance(window: &mut Window, cx: &mut App) {
    theme::set_appearance(window.appearance(), cx);
    window
        .observe_window_appearance(|window, cx| theme::set_appearance(window.appearance(), cx))
        .detach();
}

/// A window counts once it is on screen, so a panel that could not be
/// shown does not count, and one that is shown again does not count twice.
fn count_creation(id: WindowId, handle: AnyWindowHandle, cx: &mut App) {
    let registry = registry(cx);
    if registry.counted.insert(id, handle) != Some(handle) {
        *registry.created.entry(id).or_default() += 1;
    }
}

/// A window counts as shown each time it is put on screen.
fn count_shown(id: WindowId, cx: &mut App) {
    *registry(cx).shown.entry(id).or_default() += 1;
}

/// Places the panel on the work area the overlay gives and shows it as the
/// overlay does. A panel that has no frame is removed, since a hidden
/// window the registry lists as open would make the next open a no-op.
///
/// AppKit runs GPUI's window callbacks from inside the placing and
/// ordering front, and those callbacks need the `App` borrow, so the
/// platform calls run outside any update. They may close the window, and
/// a window that is no longer the open one is left to whoever replaced it.
fn show_panel<W: WindowSpec>(
    handle: WindowHandle<W>,
    platform: Option<&MainThreadPlatform>,
    cx: &mut AsyncApp,
) -> Result<(), ShellError> {
    let Some(platform) = platform else {
        cx.update(|cx| force_close(W::ID, cx));
        return Err(ShellError::NotShown { window: W::ID });
    };
    let work_area = place_panel(handle, platform, cx)?;
    let raw = panel_handle(handle, platform, cx).ok_or(ShellError::NotOpen(W::ID))?;
    let shown = present::call_native(platform, raw, |platform, raw| platform.overlay.show(raw));
    cx.update(|cx| {
        if !is_open_window::<W>(handle, cx) {
            return Err(ShellError::NotOpen(W::ID));
        }
        if !shown {
            // The refusal is logged by the platform call.
            force_close(W::ID, cx);
            return Err(ShellError::NotShown { window: W::ID });
        }
        if platform.overlay.creation() == OverlayCreation::Dialog {
            refit_when_the_display_shrinks(handle, platform.clone(), work_area, cx);
        }
        if let Some(duration) = fade::shown::<W>(handle, cx) {
            start_fading_in(W::ID, duration, cx);
        }
        count_creation(W::ID, handle.into(), cx);
        count_shown(W::ID, cx);
        Ok(())
    })
}

/// The raw handle of the panel while it is still the open window, taken
/// afresh before each platform call and used at once, as the callbacks
/// the call before could have closed the window.
fn panel_handle<W: WindowSpec>(
    handle: WindowHandle<W>,
    platform: &MainThreadPlatform,
    cx: &mut AsyncApp,
) -> Option<RawWindowHandle> {
    handle
        .update(cx, |_, window, cx| {
            let current = is_open_window::<W>(handle, cx);
            current
                .then(|| platform.overlay.handle_of(window))
                .flatten()
        })
        .ok()
        .flatten()
}

/// Asks the overlay for the work area of the window's display, lets the
/// view pick its frame there and has the overlay place the window at it,
/// applying in GPUI what the overlay leaves to the app. Returns the work
/// area. Without a work area or a frame, or when the overlay refuses, the
/// panel is closed.
fn place_panel<W: WindowSpec>(
    handle: WindowHandle<W>,
    platform: &MainThreadPlatform,
    cx: &mut AsyncApp,
) -> Result<Rect, ShellError> {
    let fitted = cx.update(|cx| {
        handle.update(cx, |view, window, cx| {
            let work_area = platform
                .overlay
                .work_area(overlay::display_bounds(window, cx))?;
            Some((work_area, view.place(work_area)?))
        })
    });
    let Ok(Some((work_area, frame))) = fitted else {
        cx.update(|cx| force_close(W::ID, cx));
        return Err(ShellError::NotShown { window: W::ID });
    };
    let raw = panel_handle(handle, platform, cx).ok_or(ShellError::NotOpen(W::ID))?;
    let placed = match platform.overlay.place(raw, frame) {
        Ok(placed) => placed,
        Err(error) => {
            log::warn!(reason:% = Chain(&error); "Could not place the panel: {}", Chain(&error));
            return cx.update(|cx| {
                if !is_open_window::<W>(handle, cx) {
                    return Err(ShellError::NotOpen(W::ID));
                }
                force_close(W::ID, cx);
                Err(ShellError::NotShown { window: W::ID })
            });
        }
    };
    if handle
        .update(cx, |_, window, _| overlay::apply(placed, window))
        .is_err()
    {
        return Err(ShellError::NotOpen(W::ID));
    }
    Ok(work_area)
}

/// Places a dialog panel again when the display the window is on turns
/// out to have a smaller work area than the one it was fitted to. The
/// compositor places a dialog itself and names the window's display only
/// after it has shown the window, so the first fit takes the tallest
/// display GPUI knows; GPUI reports the real one through the window's
/// display observers. A pop-up is placed by the app on the display it
/// chose, so it needs no refit. A failed refit closes the panel, as a
/// failed show does.
fn refit_when_the_display_shrinks<W: WindowSpec>(
    handle: WindowHandle<W>,
    platform: MainThreadPlatform,
    work_area: Rect,
    cx: &mut App,
) {
    let mut fitted_height = work_area.height;
    torchsnap_ui::released::ignore_released(handle.update(cx, |_, window, _| {
        window
            .observe_window_display(move |window, cx| {
                let display = overlay::display_bounds(window, cx);
                let Some(work_area) = platform.overlay.work_area(display) else {
                    return;
                };
                if work_area.height >= fitted_height {
                    return;
                }
                fitted_height = work_area.height;
                let platform = platform.clone();
                // The observer runs inside the window's update, and the
                // placing must not.
                cx.spawn(async move |cx| refit_panel(handle, &platform, cx))
                    .detach();
            })
            .detach();
    }));
}

/// Places the shown panel again on the work area of its display. A panel
/// that is fading out or was replaced meanwhile is left alone: closing it
/// on a failed refit would close the window that replaced it.
fn refit_panel<W: WindowSpec>(
    handle: WindowHandle<W>,
    platform: &MainThreadPlatform,
    cx: &mut AsyncApp,
) {
    if !cx.update(|cx| is_open_window(handle, cx)) {
        return;
    }
    if let Err(error) = place_panel(handle, platform, cx) {
        log::warn!(reason:% = Chain(&error); "Could not place the panel again: {}", Chain(&error));
    }
}

/// Notes that the window `id` fades in for `duration` from now. A fade-in
/// that starts while another runs takes over its waiters.
fn start_fading_in(id: WindowId, duration: Duration, cx: &mut App) {
    let waiters = registry(cx)
        .fading_in
        .remove(&id)
        .map(|fading| fading.waiters)
        .unwrap_or_default();
    let timer = cx.spawn(async move |cx| {
        cx.background_executor().timer(duration).await;
        cx.update(|cx| end_fading_in(id, cx));
    });
    registry(cx)
        .fading_in
        .insert(id, FadingIn { timer, waiters });
}

fn end_fading_in(id: WindowId, cx: &mut App) {
    let Some(fading) = registry(cx).fading_in.remove(&id) else {
        return;
    };
    // Dropping the task would cancel the code that is running it.
    fading.timer.detach();
    for waiter in fading.waiters {
        waiter(cx);
    }
}

/// Whether `handle` is still the open window of its id.
fn is_open_window<W: WindowSpec>(handle: WindowHandle<W>, cx: &mut App) -> bool {
    registry(cx).open.get(&W::ID) == Some(&handle.into())
}

/// Re-reads `may_close` and enables or disables the close button to
/// match. A window whose answer changes (the welcome, on its last page)
/// calls this after the change.
pub fn sync_close_button(id: WindowId, cx: &mut App) {
    let Some(handle) = registry(cx).open.get(&id).copied() else {
        return;
    };
    let Some(may_close) = registry(cx)
        .windows
        .get(&id)
        .and_then(|registered| registered.may_close.clone())
    else {
        return;
    };
    let enabled = may_close(handle, cx);
    let platform = MainThreadPlatform::current();
    torchsnap_ui::released::ignore_released(handle.update(cx, |_, window, _| {
        present::set_close_enabled(window, platform.as_ref(), enabled)
    }));
}

// =========================================================
// Closing
// =========================================================

/// Closes the window `id` unless its `may_close` refuses. Returns whether
/// it is closed afterwards.
pub fn close(id: WindowId, cx: &mut App) -> bool {
    let Some(handle) = registry(cx).open.get(&id).copied() else {
        // A window that is still to be created never appears.
        cancel_opening(id, cx);
        return true;
    };
    let may_close = registry(cx)
        .windows
        .get(&id)
        .and_then(|registered| registered.may_close.clone());
    if let Some(may_close) = may_close
        && !may_close(handle, cx)
    {
        return false;
    }
    force_close(id, cx);
    true
}

/// Closes the window `id` whatever its `may_close` says: quit, and a
/// window that finished its job. A window that is fading out is removed
/// at once, and one that is still to be created never appears.
pub fn force_close(id: WindowId, cx: &mut App) {
    if let Some(handle) = registry(cx).open.remove(&id) {
        before_remove(id, handle, cx);
        torchsnap_ui::released::ignore_released(
            handle.update(cx, |_, window, _| remove_window(window)),
        );
    }
    finish_close(id, End::Forced, cx);
    cancel_opening(id, cx);
}

/// Drops the pending open of `id`, so GPUI never creates its window, and
/// tells its waiters the window is not open. A window GPUI already
/// created is closed through `open`, not here.
fn cancel_opening(id: WindowId, cx: &mut App) {
    let Some(opening) = registry(cx).opening.remove(&id) else {
        return;
    };
    (opening.cancel)();
    drop(opening.task);
    let outcome = Err(ShellError::NotOpen(id));
    for waiter in opening.waiters {
        waiter(&outcome, cx);
    }
}

/// Closes every window at once, whatever its `may_close` says and whether it
/// fades out: the quit takes the app off the screen before it waits for the
/// gadgets.
pub fn force_close_all(cx: &mut App) {
    let registry = registry(cx);
    let ids: Vec<WindowId> = registry
        .open
        .keys()
        .chain(registry.closing.keys())
        .chain(registry.opening.keys())
        .copied()
        .collect();
    for id in ids {
        force_close(id, cx);
    }
}

/// The fade the window `id` was registered with.
pub(super) fn fade_spec(id: WindowId, cx: &mut App) -> Option<FadeSpec> {
    registry(cx).windows.get(&id)?.fade
}

/// The handle of the open window `id`, for the fade to start on.
pub(super) fn open_handle(id: WindowId, cx: &mut App) -> Option<AnyWindowHandle> {
    registry(cx).open.get(&id).copied()
}

/// How long the window `id` still shows something before it fades out
/// (`WindowSpec::before_fade_out`).
pub(super) fn before_fade_out(id: WindowId, handle: AnyWindowHandle, cx: &mut App) -> Duration {
    let hook = registry(cx)
        .windows
        .get(&id)
        .and_then(|registered| registered.before_fade_out.clone());
    hook.map_or(Duration::ZERO, |hook| hook(handle, cx))
}

/// Removes the window `id` after `delay`. Until then the window is not open
/// as far as the registry is concerned, and opening it again removes it at
/// once. A window that is already closing keeps its first timer.
pub(super) fn close_after(id: WindowId, delay: Duration, cx: &mut App) {
    if registry(cx).closing.contains_key(&id) {
        return;
    }
    let Some(handle) = registry(cx).open.remove(&id) else {
        return;
    };
    let timer = cx.spawn(async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(|cx| finish_close(id, End::Timer, cx));
    });
    registry(cx).closing.insert(id, Closing { handle, timer });
}

/// Whether the window `id` is fading out to close.
pub fn is_closing(id: WindowId, cx: &App) -> bool {
    cx.try_global::<Registry>()
        .is_some_and(|registry| registry.closing.contains_key(&id))
}

/// How a closing window ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// The timer ran out: the window is removed.
    Timer,
    /// A forced close during the fade, or a new window of the same kind:
    /// the window is removed and the timer is dropped.
    Forced,
    /// GPUI already closed the window: only the entry goes.
    WindowGone,
}

/// Ends the close of `id`. The one place a closing window ends.
fn finish_close(id: WindowId, end: End, cx: &mut App) {
    let Some(closing) = registry(cx).closing.remove(&id) else {
        return;
    };
    if end == End::Timer {
        // Dropping the task would cancel the code that is running it.
        closing.timer.detach();
    }
    if end != End::WindowGone {
        before_remove(id, closing.handle, cx);
        torchsnap_ui::released::ignore_released(
            closing
                .handle
                .update(cx, |_, window, _| remove_window(window)),
        );
    }
}

/// Lets the window `id` end what it holds before the registry removes it
/// (`WindowSpec::before_remove`). It runs in the same turn as the removal,
/// so whatever a window opened next sees the result.
fn before_remove(id: WindowId, handle: AnyWindowHandle, cx: &mut App) {
    let hook = registry(cx)
        .windows
        .get(&id)
        .and_then(|registered| registered.before_remove.clone());
    if let Some(hook) = hook {
        hook(handle, cx);
    }
}

/// Removes `window`. Every window leaves through here (clippy's
/// `disallowed-methods` allows GPUI's `remove_window` nowhere else), so
/// the registry's view of what is open stays true.
fn remove_window(window: &mut Window) {
    #[expect(
        clippy::disallowed_methods,
        reason = "the registry is the one place that removes a window"
    )]
    window.remove_window();
}

// =========================================================
// Listing
// =========================================================

/// Every kind of window, open or not. A window is open from its creation
/// to the start of its close, so a launcher that is fading out is listed
/// as not open. Only an open window can have focus.
pub fn list(cx: &mut App) -> Vec<WindowInfo> {
    let open: BTreeMap<WindowId, AnyWindowHandle> = registry(cx).open.clone();
    WindowId::ALL
        .into_iter()
        .map(|id| {
            let handle = open.get(&id);
            let focused = handle.is_some_and(|handle| {
                handle
                    .update(cx, |_, window, _| window.is_window_active())
                    .unwrap_or(false)
            });
            WindowInfo {
                label: id.label().to_owned(),
                title: id.title().to_owned(),
                open: handle.is_some(),
                focused,
            }
        })
        .collect()
}

/// The open window of type `W`.
pub fn window_handle<W: WindowSpec>(cx: &App) -> Option<WindowHandle<W>> {
    cx.try_global::<Registry>()
        .and_then(|registry| registry.open.get(&W::ID))
        .and_then(|handle| handle.downcast::<W>())
}

/// The open window that is the application's active window, if any.
pub fn active_window(cx: &mut App) -> Option<WindowId> {
    let open: Vec<(WindowId, AnyWindowHandle)> = registry(cx)
        .open
        .iter()
        .map(|(id, handle)| (*id, *handle))
        .collect();
    open.into_iter().find_map(|(id, handle)| {
        handle
            .update(cx, |_, window, _| window.is_window_active())
            .ok()
            .filter(|active| *active)
            .map(|_| id)
    })
}

/// Minimizes the window `id`.
pub fn minimize(id: WindowId, cx: &mut App) {
    if let Some(handle) = registry(cx).open.get(&id).copied() {
        torchsnap_ui::released::ignore_released(
            handle.update(cx, |_, window, _| window.minimize_window()),
        );
    }
}

/// How many times the window `id` was created since the app started. An
/// open window that is asked for again is reopened, not created.
pub fn created_count(id: WindowId, cx: &App) -> u64 {
    cx.try_global::<Registry>()
        .and_then(|registry| registry.created.get(&id).copied())
        .unwrap_or(0)
}

/// How many times the window `id` was put on screen since the app
/// started.
pub fn shown_count(id: WindowId, cx: &App) -> u64 {
    cx.try_global::<Registry>()
        .and_then(|registry| registry.shown.get(&id).copied())
        .unwrap_or(0)
}

/// The state of the open window `id`, as its `WindowSpec` reports it.
/// A window opened through `register_opener` has no snapshot.
pub fn snapshot(id: WindowId, cx: &mut App) -> Result<serde_json::Value, ShellError> {
    let snapshotter = registry(cx)
        .windows
        .get(&id)
        .ok_or(ShellError::NotRegistered(id))?
        .snapshot
        .clone();
    let handle = registry(cx)
        .open
        .get(&id)
        .copied()
        .ok_or(ShellError::NotOpen(id))?;
    snapshotter
        .and_then(|snapshotter| snapshotter(handle, cx))
        .ok_or(ShellError::NotOpen(id))
}

/// Writes the open window `id` as a PNG to `path`. The window is drawn
/// once more first, so the image shows its current state even when no
/// frame was due.
///
/// GPUI renders a window to an image only in a build with its
/// `test-support` feature, which the app's `window-screenshot` feature
/// switches on. Any other build answers [`ShellError::NoRenderer`].
fn screenshot(id: WindowId, path: &std::path::Path, cx: &mut App) -> Result<(), ShellError> {
    if !registry(cx).windows.contains_key(&id) {
        return Err(ShellError::NotRegistered(id));
    }
    let handle = registry(cx)
        .open
        .get(&id)
        .copied()
        .ok_or(ShellError::NotOpen(id))?;
    let image = render(id, handle, cx)?;
    image
        .save(path)
        .map_err(|source| ShellError::ScreenshotNotWritten {
            window: id,
            path: path.to_path_buf(),
            source,
        })
}

/// Writes the window `id` as [`screenshot`] does and calls `done` with the
/// outcome. A window that is fading in is written once the fade-in has
/// ended, so the image shows the window as it settles. Any other window is
/// written at once.
pub fn screenshot_then(
    id: WindowId,
    path: std::path::PathBuf,
    done: impl FnOnce(Result<(), ShellError>, &mut App) + 'static,
    cx: &mut App,
) {
    // A panel that is created but not yet shown is transparent, and its
    // fade-in starts only once it is shown. Its screenshot asks again then.
    if let Some(opening) = registry(cx).opening.get_mut(&id) {
        opening
            .waiters
            .push(Box::new(move |_, cx| screenshot_then(id, path, done, cx)));
        return;
    }
    let write = move |cx: &mut App| {
        let outcome = screenshot(id, &path, cx);
        done(outcome, cx);
    };
    match registry(cx).fading_in.get_mut(&id) {
        Some(fading) => fading.waiters.push(Box::new(write)),
        None => write(cx),
    }
}

#[cfg(feature = "window-screenshot")]
fn render(
    id: WindowId,
    handle: AnyWindowHandle,
    cx: &mut App,
) -> Result<image::RgbaImage, ShellError> {
    handle
        .update(cx, |_, window, cx| {
            window.draw(cx).clear(cx);
            window.render_to_image()
        })
        .map_err(|error| ShellError::OpenFailed {
            window: id,
            source: error.into(),
        })?
        .map_err(|error| ShellError::OpenFailed {
            window: id,
            source: error.into(),
        })
}

#[cfg(not(feature = "window-screenshot"))]
fn render(_: WindowId, _: AnyWindowHandle, _: &mut App) -> Result<image::RgbaImage, ShellError> {
    Err(ShellError::NoRenderer)
}

pub fn is_open(id: WindowId, cx: &App) -> bool {
    cx.try_global::<Registry>()
        .is_some_and(|registry| registry.open.contains_key(&id))
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
