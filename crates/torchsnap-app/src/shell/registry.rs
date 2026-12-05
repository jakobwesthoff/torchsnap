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

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{AnyWindowHandle, App, AppContext as _, AsyncApp, Global, Task, Window, WindowHandle};
use torchsnap_core::control::host::{StatusReport, WindowInfo};
use torchsnap_core::control::snapshot::LauncherSnapshot;
use torchsnap_core::error::Chain;

use torchsnap_platform::{MainThreadPlatform, RawWindowHandle, Rect};
use torchsnap_ui::theme;

use super::fade;
use super::present;
use super::spec::{FadeSpec, OpenRequest, Presentation, ShellError, WindowId, WindowSpec};

type Opener = Rc<dyn Fn(OpenRequest, &mut App) -> Result<(), ShellError>>;
type MayClose = Rc<dyn Fn(AnyWindowHandle, &mut App) -> bool>;
type Snapshotter = Rc<dyn Fn(AnyWindowHandle, &mut App) -> Option<serde_json::Value>>;

struct Registered {
    open: Opener,
    may_close: Option<MayClose>,
    snapshot: Option<Snapshotter>,
    fade: Option<FadeSpec>,
}

/// A window that fades out and is removed when its timer ends. It is
/// not in `open` meanwhile, so everything that asks what is open sees
/// the window as gone while GPUI still draws it.
struct Closing {
    handle: AnyWindowHandle,
    /// Dropping the task cancels the timer.
    timer: Task<()>,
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
    pub status: fn(&mut App) -> StatusReport,
    pub snapshot: fn(&mut App) -> LauncherSnapshot,
}

#[derive(Default)]
struct Registry {
    windows: BTreeMap<WindowId, Registered>,
    open: BTreeMap<WindowId, AnyWindowHandle>,
    closing: BTreeMap<WindowId, Closing>,
    launcher: Option<LauncherControl>,
    /// A show asked for before the launcher registered. Any number of
    /// early shows are one, since the launcher is either shown or not.
    show_when_registered: bool,
    /// How many times each window was created.
    created: BTreeMap<WindowId, u64>,
    /// The window each `created` count last counted, so a window counts
    /// once however many times it is shown.
    counted: BTreeMap<WindowId, AnyWindowHandle>,
    /// How many times each window was put on screen, a window that fades
    /// out and comes back included. For the launcher this is how often it
    /// was shown.
    shown: BTreeMap<WindowId, u64>,
    /// The latest panel show scheduled for each window. A show task that
    /// finds a newer one scheduled has been overtaken by it and does
    /// nothing, so a window opened, closed and opened again within one turn
    /// is ordered front and counted once.
    show_tokens: BTreeMap<WindowId, u64>,
    /// `on_window_closed` is subscribed once, by the first registration.
    watching_closes: bool,
}

impl Global for Registry {}

fn registry(cx: &mut App) -> &mut Registry {
    cx.default_global::<Registry>()
}

/// Drops the entry of a window GPUI closed by itself (the native close
/// button, a quit), so `is_open` does not outlive the window.
fn watch_closes(cx: &mut App) {
    if std::mem::replace(&mut registry(cx).watching_closes, true) {
        return;
    }
    cx.on_window_closed(|cx, _| {
        let alive: Vec<AnyWindowHandle> = cx.windows();
        registry(cx).open.retain(|_, handle| alive.contains(handle));
        let gone: Vec<WindowId> = registry(cx)
            .closing
            .iter()
            .filter(|(_, closing)| !alive.contains(&closing.handle))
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
    let open: Opener = Rc::new(|request, cx| {
        let params = W::params(request).ok_or(ShellError::WrongRequest(W::ID))?;
        open_spec::<W>(params, cx)
    });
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
    registry(cx).windows.insert(
        W::ID,
        Registered {
            open,
            may_close: Some(may_close),
            snapshot: Some(snapshot),
            fade: W::FADE,
        },
    );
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
pub fn open(request: OpenRequest, cx: &mut App) -> Result<(), ShellError> {
    let id = request.window_id();
    let open = registry(cx)
        .windows
        .get(&id)
        .map(|registered| registered.open.clone())
        .ok_or(ShellError::NotRegistered(id))?;
    let result = open(request, cx);
    if let Err(error) = &result {
        log::warn!("{}", Chain(error));
    }
    result
}

fn open_spec<W: WindowSpec>(params: W::Params, cx: &mut App) -> Result<(), ShellError> {
    if let Some(message) = W::unavailable(cx) {
        return Err(ShellError::Unavailable {
            window: W::ID,
            reason: message,
        });
    }
    W::before_open(cx);
    // A window that is fading out to close is shown again instead of
    // being replaced, so nothing flashes and no second window exists.
    let revived = cancel_close(W::ID, cx);
    let existing = registry(cx)
        .open
        .get(&W::ID)
        .and_then(|handle| handle.downcast::<W>());
    if let Some(handle) = existing {
        // Reopening consumes the parameters, so a window that went away
        // without the registry noticing is reported, not opened anew.
        let reopened = handle.update(cx, |view, window, cx| {
            view.reopen(params, window, cx);
            if revived {
                view.revive(window, cx);
            }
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
        if revived {
            // The window may have lost key status while it faded out, and
            // a panel becomes key only through its presentation.
            if W::PRESENTATION == Presentation::Panel {
                show_panel(
                    handle,
                    MainThreadPlatform::current().as_ref(),
                    FollowUp::Revived,
                    cx,
                )?;
            } else {
                // Not counted as a show: no window that opens by activation
                // fades, so none is ever revived. A window that starts to
                // fade must count here.
                fade::revived::<W>(handle, cx);
            }
        }
        return Ok(());
    }

    let platform = MainThreadPlatform::current();
    let mut options = W::options(&params, cx);
    if W::PRESENTATION == Presentation::Activate {
        let screen = platform
            .as_ref()
            .and_then(|platform| platform.window.cursor_display());
        present::centre_on(&mut options, screen, cx);
    }
    let handle: WindowHandle<W> = cx
        .open_window(options, |window, cx| {
            // A panel is prepared before its first frame, so it never
            // shows with a title bar.
            match W::PRESENTATION {
                Presentation::Panel => present::prepare_panel(window, platform.as_ref()),
                Presentation::Activate => present::prepare_auxiliary(window, platform.as_ref()),
            }
            // Before the first frame, so that frame is already transparent.
            fade::opened::<W>(window, cx);
            follow_appearance(window, cx);
            cx.new(|cx| W::build(params, window, cx))
        })
        .map_err(|error| ShellError::OpenFailed {
            window: W::ID,
            source: error.into(),
        })?;
    registry(cx).open.insert(W::ID, handle.into());

    match W::PRESENTATION {
        Presentation::Activate => {
            sync_close_button(W::ID, cx);
            // The window becomes key only once the app is active.
            present::activate_app(cx);
            torchsnap_ui::released::ignore_released(
                handle.update(cx, |_, window, _| window.activate_window()),
            );
            count_creation(W::ID, handle.into(), cx);
            count_shown(W::ID, cx);
            Ok(())
        }
        Presentation::Panel => show_panel(handle, platform.as_ref(), FollowUp::Opened, cx),
    }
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

/// A window counts as shown each time it is put on screen, whether it was
/// just created or came back from a fade-out.
fn count_shown(id: WindowId, cx: &mut App) {
    *registry(cx).shown.entry(id).or_default() += 1;
}

/// What runs once a panel is on screen.
#[derive(Clone, Copy)]
enum FollowUp {
    /// A window that was just created.
    Opened,
    /// A window that was fading out and came back.
    Revived,
}

/// Places the panel on the work area of the screen under the cursor and
/// shows it without activating the app. A panel that has no frame is
/// removed, since a hidden window the registry lists as open would make
/// the next open a no-op.
///
/// AppKit runs GPUI's window callbacks from inside the placing and
/// ordering front, and those callbacks need the `App` borrow. The native
/// calls therefore run in a task, where no update is under way. The
/// frame is decided here and the window's state changes (the fade, the
/// count) follow in the task once the panel is shown.
fn show_panel<W: WindowSpec>(
    handle: WindowHandle<W>,
    platform: Option<&MainThreadPlatform>,
    follow_up: FollowUp,
    cx: &mut App,
) -> Result<(), ShellError> {
    let frame = handle.update(cx, |view, _, _| {
        platform
            .and_then(present::panel_screen)
            .and_then(|screen| view.place(screen.work_area))
    });
    if let (Ok(Some(frame)), Some(platform)) = (frame, platform) {
        let platform = platform.clone();
        let token = registry(cx).show_tokens.entry(W::ID).or_default();
        *token += 1;
        let token = *token;
        cx.spawn(async move |cx| present_panel(handle, &platform, frame, follow_up, token, cx))
            .detach();
        return Ok(());
    }
    force_close(W::ID, cx);
    Err(ShellError::NotShown { window: W::ID })
}

/// The task of [`show_panel`]. It does nothing when the window is no
/// longer the open one, or when a later show of the same window was
/// scheduled since: it may have been hidden, be fading out or have been
/// replaced since the task was queued.
fn present_panel<W: WindowSpec>(
    handle: WindowHandle<W>,
    platform: &MainThreadPlatform,
    frame: Rect,
    follow_up: FollowUp,
    token: u64,
    cx: &mut AsyncApp,
) {
    // The raw handle is taken afresh before each native call and used at
    // once, as the callbacks the first call runs could close the window.
    let raw_handle = |cx: &mut AsyncApp| -> Option<RawWindowHandle> {
        handle
            .update(cx, |_, window, cx| {
                let current = is_current_show::<W>(handle, token, cx);
                current.then(|| present::window_handle(window)).flatten()
            })
            .ok()
            .flatten()
    };
    let Some(raw) = raw_handle(cx) else {
        return;
    };
    let mut shown = present::place_panel(platform, raw, frame);
    if shown {
        let Some(raw) = raw_handle(cx) else {
            return;
        };
        shown = present::order_panel_front(platform, raw);
    }
    cx.update(|cx| {
        // The native calls above ran callbacks that may have scheduled
        // another show, or closed the window and opened another. That show
        // decides what happens to its window.
        if !is_current_show::<W>(handle, token, cx) {
            return;
        }
        if !shown {
            // The refusal is logged by the native call.
            force_close(W::ID, cx);
            return;
        }
        match follow_up {
            FollowUp::Opened => fade::shown::<W>(handle, cx),
            FollowUp::Revived => fade::revived::<W>(handle, cx),
        }
        count_creation(W::ID, handle.into(), cx);
        count_shown(W::ID, cx);
    });
}

/// Whether `handle` is still the open window of its id and no later show
/// of it was scheduled than the one numbered `token`.
fn is_current_show<W: WindowSpec>(handle: WindowHandle<W>, token: u64, cx: &mut App) -> bool {
    let registry = registry(cx);
    registry.open.get(&W::ID) == Some(&handle.into())
        && registry.show_tokens.get(&W::ID) == Some(&token)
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
/// at once.
pub fn force_close(id: WindowId, cx: &mut App) {
    if let Some(handle) = registry(cx).open.remove(&id) {
        torchsnap_ui::released::ignore_released(
            handle.update(cx, |_, window, _| remove_window(window)),
        );
    }
    finish_close(id, End::Forced, cx);
}

/// The fade the window `id` was registered with.
pub(super) fn fade_spec(id: WindowId, cx: &mut App) -> Option<FadeSpec> {
    registry(cx).windows.get(&id)?.fade
}

/// The handle of the open window `id`, for the fade to start on.
pub(super) fn open_handle(id: WindowId, cx: &mut App) -> Option<AnyWindowHandle> {
    registry(cx).open.get(&id).copied()
}

/// Removes the window `id` after `delay`. Until then the window is not open
/// as far as the registry is concerned, and opening it again cancels the
/// close. A window that is already closing keeps its first timer.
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

/// Brings a window that is fading out back to `open` and drops its timer.
/// Returns whether there was one.
fn cancel_close(id: WindowId, cx: &mut App) -> bool {
    let Some(closing) = registry(cx).closing.remove(&id) else {
        return false;
    };
    registry(cx).open.insert(id, closing.handle);
    true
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
    /// A forced close during the fade: the window is removed and the
    /// timer is dropped.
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
        torchsnap_ui::released::ignore_released(
            closing
                .handle
                .update(cx, |_, window, _| remove_window(window)),
        );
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
pub fn screenshot(id: WindowId, path: &std::path::Path, cx: &mut App) -> Result<(), ShellError> {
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
