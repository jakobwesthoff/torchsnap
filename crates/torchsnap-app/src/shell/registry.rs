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

/// Removes `window`. Every window leaves through here (the architecture
/// test allows GPUI's `remove_window` nowhere else), so the registry's
/// view of what is open stays true.
fn remove_window(window: &mut Window) {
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
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui::{
        Context, IntoElement, Render, Styled as _, TestAppContext, WindowOptions, div, px, size,
    };

    use torchsnap_platform::fake::Fake;
    use torchsnap_platform::{MainThreadPlatform, NativeWindow, RawWindowHandle, Rect, Screen};

    use super::*;
    use crate::shell::present;
    use crate::shell::spec::Presentation;

    /// A settings-like window that counts its reopens and can refuse to
    /// close.
    struct Probe {
        section: Option<String>,
        reopened: usize,
        closable: Rc<Cell<bool>>,
    }

    thread_local! {
        static CLOSABLE: Rc<Cell<bool>> = Rc::new(Cell::new(true));
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl WindowSpec for Probe {
        const ID: WindowId = WindowId::Settings;
        const PRESENTATION: Presentation = Presentation::Activate;
        type Params = Option<String>;

        fn params(request: OpenRequest) -> Option<Self::Params> {
            match request {
                OpenRequest::Settings { section } => Some(section),
                _ => None,
            }
        }

        fn options(_: &Self::Params, _: &App) -> WindowOptions {
            WindowOptions::default()
        }

        fn build(section: Self::Params, _: &mut Window, _: &mut Context<Self>) -> Self {
            Self {
                section,
                reopened: 0,
                closable: CLOSABLE.with(Rc::clone),
            }
        }

        fn reopen(&mut self, section: Self::Params, _: &mut Window, _: &mut Context<Self>) {
            self.section = section;
            self.reopened += 1;
        }

        fn may_close(&self, _: &App) -> bool {
            self.closable.get()
        }

        fn snapshot(&self, _: &App) -> serde_json::Value {
            serde_json::json!({ "section": self.section })
        }
    }

    #[gpui::test]
    fn a_window_that_fails_to_open_logs_the_cause_of_the_failure(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register_opener(
                WindowId::Settings,
                |_, _| {
                    Err(ShellError::OpenFailed {
                        window: WindowId::Settings,
                        source: "the display is asleep".into(),
                    })
                },
                cx,
            );
        });

        let records = crate::test_support::log_capture::logged_during(|| {
            cx.update(|cx| open(OpenRequest::Settings { section: None }, cx))
                .expect_err("the opener refuses");
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(
            records[0].message,
            "the Settings window did not open: the display is asleep"
        );
    }

    fn settings(section: &str) -> OpenRequest {
        OpenRequest::Settings {
            section: Some(section.into()),
        }
    }

    fn probe(cx: &mut TestAppContext) -> WindowHandle<Probe> {
        cx.update(|cx| {
            registry(cx)
                .open
                .get(&WindowId::Settings)
                .and_then(|handle| handle.downcast::<Probe>())
                .expect("the probe window is open")
        })
    }

    /// A panel like the launcher: never activates, placed by `place`.
    struct PanelProbe;

    impl Render for PanelProbe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl WindowSpec for PanelProbe {
        const ID: WindowId = WindowId::Launcher;
        const PRESENTATION: Presentation = Presentation::Panel;
        type Params = ();

        fn params(request: OpenRequest) -> Option<Self::Params> {
            matches!(request, OpenRequest::Launcher).then_some(())
        }

        fn options(_: &Self::Params, _: &App) -> WindowOptions {
            WindowOptions::default()
        }

        fn place(&mut self, work_area: Rect) -> Option<Rect> {
            Some(Rect::new(work_area.x, work_area.y, 100.0, 50.0))
        }

        fn build(_: Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
            note_panel_window(window, cx);
            Self
        }

        fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}

        fn snapshot(&self, _: &App) -> serde_json::Value {
            serde_json::Value::Null
        }
    }

    thread_local! {
        static REVIVES: Cell<usize> = const { Cell::new(0) };
        static BEFORE_OPENS: Cell<usize> = const { Cell::new(0) };
    }

    const FADE_OUT: Duration = Duration::from_millis(100);

    /// A panel that fades, like the launcher.
    struct FadePanel;

    impl Render for FadePanel {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            torchsnap_ui::motion::window_fade(div().size_full(), window, cx)
        }
    }

    impl WindowSpec for FadePanel {
        const ID: WindowId = WindowId::Launcher;
        const PRESENTATION: Presentation = Presentation::Panel;
        const FADE: Option<FadeSpec> = Some(FadeSpec {
            fade_in: Duration::from_millis(80),
            fade_out: FADE_OUT,
        });
        type Params = ();

        fn params(request: OpenRequest) -> Option<Self::Params> {
            matches!(request, OpenRequest::Launcher).then_some(())
        }

        fn options(_: &Self::Params, _: &App) -> WindowOptions {
            WindowOptions::default()
        }

        fn place(&mut self, work_area: Rect) -> Option<Rect> {
            Some(Rect::new(work_area.x, work_area.y, 100.0, 50.0))
        }

        fn build(_: Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self {
            note_panel_window(window, cx);
            Self
        }

        fn reopen(&mut self, _: Self::Params, _: &mut Window, _: &mut Context<Self>) {}

        fn revive(&mut self, _: &mut Window, _: &mut Context<Self>) {
            REVIVES.with(|count| count.set(count.get() + 1));
        }

        fn before_open(_: &mut App) {
            BEFORE_OPENS.with(|count| count.set(count.get() + 1));
        }

        fn snapshot(&self, _: &App) -> serde_json::Value {
            serde_json::Value::Null
        }
    }

    /// Opens a fading panel.
    fn open_fading(cx: &mut TestAppContext) -> Fake {
        let fake = fake_platform();
        REVIVES.with(|count| count.set(0));
        cx.update(|cx| {
            torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
            register::<FadePanel>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });
        cx.run_until_parked();
        fake
    }

    fn close_faded(cx: &mut TestAppContext) {
        cx.update(|cx| fade::close_faded(WindowId::Launcher, cx));
    }

    fn show_count(fake: &Fake) -> usize {
        fake.calls()
            .iter()
            .filter(|call| *call == "NativeWindow::show_without_activation")
            .count()
    }

    #[gpui::test]
    fn a_faded_close_removes_the_window_when_the_fade_ends(cx: &mut TestAppContext) {
        open_fading(cx);
        close_faded(cx);
        cx.update(|cx| {
            assert!(
                !is_open(WindowId::Launcher, cx),
                "a closing window is not open"
            );
            assert!(is_closing(WindowId::Launcher, cx));
        });
        assert_eq!(
            cx.windows().len(),
            1,
            "the window is still drawn while it fades"
        );

        cx.executor()
            .advance_clock(FADE_OUT - Duration::from_millis(1));
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1, "removed before the fade ended");

        cx.executor().advance_clock(Duration::from_millis(2));
        cx.run_until_parked();
        assert!(cx.windows().is_empty());
        cx.update(|cx| assert!(!is_closing(WindowId::Launcher, cx)));
    }

    #[gpui::test]
    fn the_list_has_every_kind_and_the_launcher_is_open_only_until_it_fades(
        cx: &mut TestAppContext,
    ) {
        open_fading(cx);
        let launcher = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let windows = list(cx);
                assert_eq!(windows.len(), WindowId::ALL.len(), "{windows:?}");
                windows
                    .into_iter()
                    .find(|w| w.label == "main")
                    .expect("the launcher is listed")
            })
        };
        assert!(launcher(cx).open);

        close_faded(cx);

        let faded = launcher(cx);
        assert!(!faded.open, "a fading launcher is not open");
        assert!(!faded.focused);
        assert_eq!(faded.title, "Torchsnap");
    }

    #[gpui::test]
    fn opening_a_closing_window_revives_it_without_a_second_window(cx: &mut TestAppContext) {
        let fake = open_fading(cx);
        close_faded(cx);
        let shown = show_count(&fake);

        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("opens again"));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(is_open(WindowId::Launcher, cx));
            assert!(!is_closing(WindowId::Launcher, cx));
            assert_eq!(created_count(WindowId::Launcher, cx), 1, "no second window");
        });
        assert_eq!(REVIVES.with(Cell::get), 1);
        assert_eq!(show_count(&fake), shown + 1, "the panel is presented again");

        cx.executor().advance_clock(FADE_OUT * 3);
        cx.run_until_parked();
        assert_eq!(
            cx.windows().len(),
            1,
            "the cancelled timer closed the window"
        );
    }

    #[gpui::test]
    fn a_show_that_revives_a_fading_panel_counts_as_a_show(cx: &mut TestAppContext) {
        open_fading(cx);
        cx.update(|cx| assert_eq!(shown_count(WindowId::Launcher, cx), 1));
        close_faded(cx);

        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("opens again"));
        cx.run_until_parked();

        cx.update(|cx| {
            assert_eq!(shown_count(WindowId::Launcher, cx), 2);
            assert_eq!(created_count(WindowId::Launcher, cx), 1, "no second window");
        });
    }

    #[gpui::test]
    fn an_open_close_open_inside_one_turn_is_one_show(cx: &mut TestAppContext) {
        let fake = fake_platform();
        cx.update(|cx| {
            torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
            register::<FadePanel>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
            fade::close_faded(WindowId::Launcher, cx);
            open(OpenRequest::Launcher, cx).expect("opens again");
        });
        cx.run_until_parked();

        assert_eq!(show_count(&fake), 1, "the panel was ordered front twice");
        cx.update(|cx| {
            assert_eq!(shown_count(WindowId::Launcher, cx), 1);
            assert_eq!(created_count(WindowId::Launcher, cx), 1);
        });
    }

    #[gpui::test]
    fn every_request_to_open_a_window_runs_its_before_open(cx: &mut TestAppContext) {
        BEFORE_OPENS.with(|count| count.set(0));
        open_fading(cx);
        let runs = || BEFORE_OPENS.with(Cell::get);
        assert_eq!(runs(), 1, "a new window");
        close_faded(cx);
        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("revives"));
        assert_eq!(runs(), 2, "a window that comes back");
        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("reopens"));
        assert_eq!(runs(), 3, "a window that is open");
    }

    #[gpui::test]
    fn reopening_a_window_that_is_not_closing_does_not_revive_it(cx: &mut TestAppContext) {
        open_fading(cx);
        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("reopens"));
        assert_eq!(REVIVES.with(Cell::get), 0);
    }

    #[gpui::test]
    fn a_second_faded_close_does_not_restart_the_fade_out(cx: &mut TestAppContext) {
        open_fading(cx);
        close_faded(cx);
        cx.executor().advance_clock(FADE_OUT / 2);
        close_faded(cx);

        cx.executor()
            .advance_clock(FADE_OUT / 2 + Duration::from_millis(1));
        cx.run_until_parked();

        assert!(
            cx.windows().is_empty(),
            "the window outlived the first fade-out"
        );
    }

    #[gpui::test]
    fn a_forced_close_during_the_fade_removes_the_window(cx: &mut TestAppContext) {
        open_fading(cx);
        close_faded(cx);
        cx.update(|cx| force_close(WindowId::Launcher, cx));
        cx.run_until_parked();
        assert!(cx.windows().is_empty());
        cx.executor().advance_clock(FADE_OUT * 3);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_window_gpui_closes_during_the_fade_leaves_no_stale_timer(cx: &mut TestAppContext) {
        open_fading(cx);
        close_faded(cx);
        let handle = cx.windows()[0];
        cx.update(|cx| {
            handle
                .update(cx, |_, window, _| window.remove_window())
                .ok()
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(!is_open(WindowId::Launcher, cx));
            assert!(!is_closing(WindowId::Launcher, cx));
        });

        // The next show creates a new window, which the old timer must not close.
        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("opens"));
        cx.executor().advance_clock(FADE_OUT * 3);
        cx.run_until_parked();
        assert_eq!(
            cx.windows().len(),
            1,
            "the stale timer closed the new window"
        );
        cx.update(|cx| assert!(is_open(WindowId::Launcher, cx)));
    }

    #[gpui::test]
    fn reduce_motion_closes_at_once(cx: &mut TestAppContext) {
        open_fading(cx);
        cx.update(|cx| torchsnap_ui::theme::Theme::set_reduce_motion(true, cx));
        close_faded(cx);
        cx.run_until_parked();
        assert!(cx.windows().is_empty());
        cx.update(|cx| assert!(!is_closing(WindowId::Launcher, cx)));
    }

    #[gpui::test]
    fn a_window_without_a_fade_closes_at_once(cx: &mut TestAppContext) {
        fake_platform();
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });
        close_faded(cx);
        cx.run_until_parked();
        assert!(cx.windows().is_empty());
    }

    #[gpui::test]
    fn a_faded_close_of_a_window_that_is_not_open_does_nothing(cx: &mut TestAppContext) {
        open_fading(cx);
        cx.update(|cx| force_close(WindowId::Launcher, cx));
        close_faded(cx);
        cx.update(|cx| assert!(!is_closing(WindowId::Launcher, cx)));
    }

    // =========================================================
    // Native calls that re-enter GPUI, as AppKit's callbacks do
    // =========================================================

    thread_local! {
        /// The window of the panel probe built last, which the fake's
        /// native calls cannot name: they get a stand-in raw handle.
        static PANEL_WINDOW: Cell<Option<AnyWindowHandle>> = const { Cell::new(None) };
        /// How often the bounds observers of the panel probes ran.
        static BOUNDS_RUNS: Cell<usize> = const { Cell::new(0) };
    }

    fn note_panel_window<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
        PANEL_WINDOW.with(|slot| slot.set(Some(window.window_handle())));
        cx.observe_window_bounds(window, |_, _, _| {
            BOUNDS_RUNS.with(|runs| runs.set(runs.get() + 1));
        })
        .detach();
    }

    /// A fake whose `set_frame` and `show_without_activation` first run
    /// `hook`, the way AppKit runs GPUI's callbacks synchronously from
    /// inside those calls.
    struct Reentrant {
        fake: Fake,
        hook: Box<dyn Fn()>,
    }

    impl NativeWindow for Reentrant {
        fn prepare_panel(&self, window: RawWindowHandle) -> torchsnap_platform::PlatformResult<()> {
            self.fake.prepare_panel(window)
        }
        fn set_frame(
            &self,
            window: RawWindowHandle,
            frame: Rect,
        ) -> torchsnap_platform::PlatformResult<()> {
            (self.hook)();
            self.fake.set_frame(window, frame)
        }
        fn show_without_activation(
            &self,
            window: RawWindowHandle,
        ) -> torchsnap_platform::PlatformResult<()> {
            (self.hook)();
            self.fake.show_without_activation(window)
        }
        fn set_collection_behavior(
            &self,
            window: RawWindowHandle,
        ) -> torchsnap_platform::PlatformResult<()> {
            self.fake.set_collection_behavior(window)
        }
        fn set_close_enabled(
            &self,
            window: RawWindowHandle,
            enabled: bool,
        ) -> torchsnap_platform::PlatformResult<()> {
            self.fake.set_close_enabled(window, enabled)
        }
        fn screens(&self) -> Vec<Screen> {
            self.fake.screens()
        }
        fn cursor(&self) -> (f64, f64) {
            self.fake.cursor()
        }
        fn main_screen_scale(&self) -> f64 {
            self.fake.main_screen_scale()
        }
    }

    /// Installs a recording fake whose window calls run `hook` first.
    fn reentrant_platform(hook: impl Fn() + 'static) -> Fake {
        let fake = Fake::new();
        MainThreadPlatform {
            window: Rc::new(Reentrant {
                fake: fake.clone(),
                hook: Box::new(hook),
            }),
            ..fake.main_thread()
        }
        .install();
        BOUNDS_RUNS.with(|runs| runs.set(0));
        fake
    }

    /// What GPUI's own callbacks do when AppKit calls them: update the
    /// window through the async context, which fails while the app is
    /// borrowed.
    fn bounds_callback(
        cx: &TestAppContext,
        results: &Rc<RefCell<Vec<Result<(), String>>>>,
    ) -> impl Fn() + 'static {
        let async_cx = cx.to_async();
        let results = results.clone();
        move || {
            let handle = PANEL_WINDOW
                .with(Cell::get)
                .expect("the panel is built before it is placed");
            let result = handle
                .update(&mut async_cx.clone(), |_, window, cx| {
                    window.bounds_changed(cx)
                })
                .map_err(|error| error.to_string());
            results.borrow_mut().push(result);
        }
    }

    #[gpui::test]
    fn the_native_show_runs_with_no_app_borrow(cx: &mut TestAppContext) {
        let results = Rc::new(RefCell::new(Vec::new()));
        reentrant_platform(bounds_callback(cx, &results));
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });
        cx.run_until_parked();

        assert_eq!(
            *results.borrow(),
            [Ok(()), Ok(())],
            "set_frame and show_without_activation each re-enter GPUI"
        );
        assert_eq!(BOUNDS_RUNS.with(Cell::get), 2);
    }

    #[gpui::test]
    fn the_placement_resize_reaches_the_window(cx: &mut TestAppContext) {
        let resizing = cx.clone();
        reentrant_platform(move || {
            let handle = PANEL_WINDOW
                .with(Cell::get)
                .expect("the panel is built before it is placed");
            resizing.simulate_window_resize(handle, size(px(100.), px(50.)));
        });
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });
        cx.run_until_parked();

        let handle = PANEL_WINDOW.with(Cell::get).expect("the panel is built");
        let viewport = cx
            .update(|cx| handle.update(cx, |_, window, _| window.viewport_size()))
            .expect("the window exists");
        assert_eq!(viewport, size(px(100.), px(50.)));
    }

    #[gpui::test]
    fn a_revived_panel_is_shown_with_no_app_borrow(cx: &mut TestAppContext) {
        let results = Rc::new(RefCell::new(Vec::new()));
        reentrant_platform(bounds_callback(cx, &results));
        REVIVES.with(|count| count.set(0));
        cx.update(|cx| {
            torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
            register::<FadePanel>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });
        cx.run_until_parked();
        close_faded(cx);
        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("opens again"));
        cx.run_until_parked();

        assert_eq!(REVIVES.with(Cell::get), 1);
        assert_eq!(*results.borrow(), [Ok(()), Ok(()), Ok(()), Ok(())]);
    }

    #[gpui::test]
    fn a_panel_shows_and_counts_only_after_the_next_turn(cx: &mut TestAppContext) {
        let fake = fake_platform();
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
            assert_eq!(created_count(WindowId::Launcher, cx), 0);
        });
        assert_eq!(show_count(&fake), 0, "the panel is not ordered front yet");
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 1));
        let calls = fake.calls();
        assert_eq!(calls.len(), 4, "{calls:?}");
        assert!(calls[1].starts_with("NativeWindow::set_frame"), "{calls:?}");
        assert_eq!(calls[2], "NativeWindow::unhide_app");
        assert_eq!(calls[3], "NativeWindow::show_without_activation");
    }

    #[gpui::test]
    fn a_panel_removed_before_its_show_task_runs_is_not_shown(cx: &mut TestAppContext) {
        let fake = fake_platform();
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
            force_close(WindowId::Launcher, cx);
        });
        cx.run_until_parked();
        assert_eq!(show_count(&fake), 0);
        cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 0));
    }

    #[gpui::test]
    fn a_panel_that_starts_closing_before_its_show_task_runs_is_not_shown(cx: &mut TestAppContext) {
        let fake = fake_platform();
        REVIVES.with(|count| count.set(0));
        cx.update(|cx| {
            torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
            register::<FadePanel>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
            fade::close_faded(WindowId::Launcher, cx);
        });
        cx.run_until_parked();
        assert_eq!(show_count(&fake), 0);
        cx.update(|cx| {
            assert_eq!(created_count(WindowId::Launcher, cx), 0);
            assert!(is_closing(WindowId::Launcher, cx));
        });
    }

    #[gpui::test]
    fn a_panel_removed_while_it_is_placed_is_not_ordered_front(cx: &mut TestAppContext) {
        let async_cx = cx.to_async();
        let fake = reentrant_platform(move || {
            // AppKit's callbacks of the placing could end in a close.
            async_cx
                .clone()
                .update(|cx| force_close(WindowId::Launcher, cx));
        });
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });
        cx.run_until_parked();
        assert_eq!(show_count(&fake), 0);
        cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 0));
    }

    #[gpui::test]
    fn a_refused_show_leaves_a_window_that_a_newer_show_wants(cx: &mut TestAppContext) {
        let async_cx = cx.to_async();
        let calls = Rc::new(Cell::new(0));
        let fake = reentrant_platform({
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                // The first show's order-front call (its second native
                // call): AppKit's callbacks could end in a hide and a show.
                if calls.get() == 2 {
                    async_cx.clone().update(|cx| {
                        fade::close_faded(WindowId::Launcher, cx);
                        open(OpenRequest::Launcher, cx).expect("opens again");
                    });
                }
            }
        });
        fake.fail("NativeWindow::show_without_activation");
        cx.update(|cx| {
            torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
            register::<FadePanel>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });

        cx.run_until_parked();

        assert_eq!(
            show_count(&fake),
            2,
            "the refusal of the first show removed the window the second wanted"
        );
    }

    #[gpui::test]
    fn a_panel_opened_again_before_its_show_task_runs_is_shown_once(cx: &mut TestAppContext) {
        let fake = fake_platform();
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
            force_close(WindowId::Launcher, cx);
            open(OpenRequest::Launcher, cx).expect("opens again");
        });
        cx.run_until_parked();
        assert_eq!(show_count(&fake), 1, "the first window's task showed it");
        cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 1));
    }

    #[gpui::test]
    fn a_panel_revived_after_its_first_show_task_was_skipped_is_shown_and_counted(
        cx: &mut TestAppContext,
    ) {
        let fake = fake_platform();
        cx.update(|cx| {
            torchsnap_ui::theme::Theme::set_reduce_motion(false, cx);
            register::<FadePanel>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
            fade::close_faded(WindowId::Launcher, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("opens again"));
        cx.run_until_parked();
        assert_eq!(show_count(&fake), 1);
        cx.update(|cx| assert_eq!(created_count(WindowId::Launcher, cx), 1));
    }

    /// Installs a fresh recording fake as the main-thread platform.
    fn fake_platform() -> Fake {
        let fake = Fake::new();
        fake.main_thread().install();
        fake
    }

    #[gpui::test]
    fn an_auxiliary_window_gets_its_collection_behaviour_and_activates_the_app(
        cx: &mut TestAppContext,
    ) {
        let fake = fake_platform();
        let before = present::activations();
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
        });
        assert_eq!(
            fake.calls(),
            [
                "NativeWindow::set_collection_behavior",
                "NativeWindow::set_close_enabled true"
            ]
        );
        assert_eq!(present::activations(), before + 1);
    }

    #[gpui::test]
    fn the_panel_is_prepared_placed_and_shown_without_activating_the_app(cx: &mut TestAppContext) {
        let fake = fake_platform();
        let before = present::activations();
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });
        cx.run_until_parked();
        let calls = fake.calls();
        assert_eq!(calls.len(), 4, "{calls:?}");
        assert_eq!(calls[0], "NativeWindow::prepare_panel");
        assert!(calls[1].starts_with("NativeWindow::set_frame"), "{calls:?}");
        assert_eq!(
            calls[2], "NativeWindow::unhide_app",
            "a hidden app swallows a window that is ordered front"
        );
        assert_eq!(calls[3], "NativeWindow::show_without_activation");
        assert_eq!(present::activations(), before, "a panel never activates");
    }

    #[gpui::test]
    fn a_panel_goes_to_the_work_area_of_the_cursor_screen(cx: &mut TestAppContext) {
        let fake = fake_platform();
        {
            let mut state = fake.state();
            let frame = Rect::new(1440.0, 0.0, 1920.0, 1080.0);
            state.screens.push(Screen {
                frame,
                work_area: Rect::new(1440.0, 70.0, 1920.0, 1000.0),
                scale: 1.0,
                display_id: 2,
            });
            state.cursor = (2000.0, 500.0);
        }
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("opens");
        });
        cx.run_until_parked();
        let frame = fake
            .calls()
            .into_iter()
            .find(|call| call.starts_with("NativeWindow::set_frame"))
            .expect("the panel was placed");
        assert!(frame.contains("x: 1440.0, y: 70.0"), "{frame}");
    }

    #[gpui::test]
    fn a_failed_show_removes_the_panel(cx: &mut TestAppContext) {
        let fake = fake_platform();
        fake.fail("NativeWindow::show_without_activation");
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("the open is scheduled");
            assert!(
                is_open(WindowId::Launcher, cx),
                "removed once the show fails"
            );
        });
        cx.run_until_parked();
        cx.update(|cx| assert!(!is_open(WindowId::Launcher, cx)));
        assert!(cx.windows().is_empty());
    }

    #[gpui::test]
    fn an_auxiliary_window_opens_centred_on_the_cursor_display(cx: &mut TestAppContext) {
        let fake = fake_platform();
        let screen = fake.state().screens[0];
        cx.update(|cx| {
            let mut options = WindowOptions {
                window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                    gpui::point(gpui::px(0.), gpui::px(0.)),
                    gpui::size(gpui::px(720.), gpui::px(520.)),
                ))),
                ..Default::default()
            };
            present::centre_on(&mut options, Some(screen), cx);
            assert!(options.display_id == Some(gpui::DisplayId::new(1)));
            let Some(gpui::WindowBounds::Windowed(bounds)) = options.window_bounds else {
                panic!("windowed bounds expected");
            };
            // The test display is 1920x1080 and has no menu bar or Dock.
            assert_eq!(
                (bounds.origin.x, bounds.origin.y),
                (gpui::px(600.), gpui::px(280.))
            );
        });
    }

    #[gpui::test]
    fn a_window_whose_may_close_is_false_opens_with_a_disabled_close_button(
        cx: &mut TestAppContext,
    ) {
        let fake = fake_platform();
        CLOSABLE.with(|closable| closable.set(false));
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
        });
        assert!(
            fake.calls()
                .contains(&"NativeWindow::set_close_enabled false".to_owned())
        );
        CLOSABLE.with(|closable| closable.set(true));
        cx.update(|cx| sync_close_button(WindowId::Settings, cx));
        assert_eq!(
            fake.calls().last().map(String::as_str),
            Some("NativeWindow::set_close_enabled true")
        );
    }

    #[gpui::test]
    fn an_unregistered_window_does_not_open(cx: &mut TestAppContext) {
        let result = cx.update(|cx| open(OpenRequest::Console, cx));
        assert!(matches!(
            result,
            Err(ShellError::NotRegistered(WindowId::Console))
        ));
    }

    #[gpui::test]
    fn a_second_open_reopens_the_same_window(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
            open(settings("gadgets"), cx).expect("reopens");
        });
        assert_eq!(cx.windows().len(), 1);
        let handle = probe(cx);
        cx.update(|cx| {
            let view = handle.read(cx).expect("open");
            assert_eq!(view.reopened, 1);
            assert_eq!(view.section.as_deref(), Some("gadgets"));
        });
    }

    #[gpui::test]
    fn an_opened_window_installs_the_theme_of_its_own_appearance(cx: &mut TestAppContext) {
        use torchsnap_ui::theme::{Appearance, Theme};

        // The test window reports Light, so a theme left at Dark shows that
        // the open did not read the new window's appearance.
        cx.update(|cx| {
            Theme::sync(gpui::WindowAppearance::Dark, cx);
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
        });
        assert_eq!(cx.update(|cx| Theme::of(cx).appearance), Appearance::Light);
    }

    #[gpui::test]
    fn close_respects_may_close_and_force_close_does_not(cx: &mut TestAppContext) {
        CLOSABLE.with(|closable| closable.set(false));
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
            assert!(!close(WindowId::Settings, cx));
            assert!(is_open(WindowId::Settings, cx));
            force_close(WindowId::Settings, cx);
            assert!(!is_open(WindowId::Settings, cx));
        });
        cx.run_until_parked();
        assert!(cx.windows().is_empty());
        CLOSABLE.with(|closable| closable.set(true));
    }

    #[gpui::test]
    fn a_window_closed_by_gpui_leaves_the_registry(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
        });
        let handle = probe(cx);
        cx.update(|cx| {
            handle
                .update(cx, |_, window, _| window.remove_window())
                .expect("open");
        });
        cx.run_until_parked();
        assert!(!cx.update(|cx| is_open(WindowId::Settings, cx)));
    }

    #[gpui::test]
    fn close_removes_the_window_and_the_entry(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
            assert!(close(WindowId::Settings, cx));
            assert!(!is_open(WindowId::Settings, cx));
        });
        cx.run_until_parked();
        assert!(cx.windows().is_empty());
    }

    #[gpui::test]
    fn a_request_for_another_window_is_refused_by_the_opener(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register_opener(
                WindowId::Settings,
                |request, _| {
                    Probe::params(request)
                        .map(|_| ())
                        .ok_or(ShellError::WrongRequest(WindowId::Settings))
                },
                cx,
            );
            open(settings("x"), cx).expect("opens");
        });
    }

    #[gpui::test]
    fn a_snapshot_is_the_state_of_the_open_window(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("gadgets"), cx).expect("opens");
            assert_eq!(
                snapshot(WindowId::Settings, cx).expect("a snapshot"),
                serde_json::json!({"section": "gadgets"})
            );
        });
    }

    #[gpui::test]
    fn a_snapshot_follows_a_reopen(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
            open(settings("gadgets"), cx).expect("reopens");
            assert_eq!(
                snapshot(WindowId::Settings, cx).expect("a snapshot"),
                serde_json::json!({"section": "gadgets"})
            );
        });
    }

    #[gpui::test]
    fn a_snapshot_of_a_closed_or_unknown_window_is_an_error(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert!(matches!(
                snapshot(WindowId::Settings, cx),
                Err(ShellError::NotRegistered(WindowId::Settings))
            ));
            register::<Probe>(cx);
            assert!(matches!(
                snapshot(WindowId::Settings, cx),
                Err(ShellError::NotOpen(WindowId::Settings))
            ));
        });
    }

    #[gpui::test]
    fn a_window_without_a_spec_has_no_snapshot(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
            register_opener(WindowId::Settings, |_, _| Ok(()), cx);
            assert!(matches!(
                snapshot(WindowId::Settings, cx),
                Err(ShellError::NotOpen(WindowId::Settings))
            ));
        });
    }

    #[gpui::test]
    fn creating_a_window_counts_and_reopening_it_does_not(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            assert_eq!(created_count(WindowId::Settings, cx), 0);
            open(settings("general"), cx).expect("opens");
            open(settings("gadgets"), cx).expect("reopens");
            assert_eq!(created_count(WindowId::Settings, cx), 1);
            assert_eq!(shown_count(WindowId::Settings, cx), 1);
            assert!(close(WindowId::Settings, cx));
            open(settings("general"), cx).expect("opens again");
            assert_eq!(created_count(WindowId::Settings, cx), 2);
            assert_eq!(shown_count(WindowId::Settings, cx), 2);
        });
    }

    #[gpui::test]
    fn a_panel_that_could_not_be_shown_is_not_counted(cx: &mut TestAppContext) {
        let fake = fake_platform();
        fake.fail("NativeWindow::show_without_activation");
        cx.update(|cx| {
            register::<PanelProbe>(cx);
            open(OpenRequest::Launcher, cx).expect("the open is scheduled");
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(created_count(WindowId::Launcher, cx), 0);
            assert_eq!(shown_count(WindowId::Launcher, cx), 0);
        });
    }

    #[gpui::test]
    fn opening_a_shown_panel_again_is_not_another_show(cx: &mut TestAppContext) {
        open_fading(cx);
        cx.update(|cx| open(OpenRequest::Launcher, cx).expect("reopens"));
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(shown_count(WindowId::Launcher, cx), 1));
    }

    #[cfg(not(feature = "window-screenshot"))]
    #[gpui::test]
    fn a_build_without_the_renderer_says_so(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            open(settings("general"), cx).expect("opens");
            assert!(matches!(
                screenshot(WindowId::Settings, std::path::Path::new("/tmp/x.png"), cx),
                Err(ShellError::NoRenderer)
            ));
        });
    }

    #[gpui::test]
    fn a_screenshot_of_a_window_that_is_not_open_is_an_error(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register::<Probe>(cx);
            assert!(matches!(
                screenshot(WindowId::Settings, std::path::Path::new("/tmp/x.png"), cx),
                Err(ShellError::NotOpen(WindowId::Settings))
            ));
        });
    }
}
