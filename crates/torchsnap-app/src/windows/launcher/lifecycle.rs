// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's life outside its view: the one window, showing and
//! hiding it and the query kept while it is hidden. The window picks its
//! mascot when it is built (`mascot_lifecycle`) and drops it with itself.
//!
//! The window exists only while shown: hiding removes it, which frees its
//! drawable and atlas, and the next show creates it again. In a
//! measurement, that kept the process at about 44 MB idle, where ordering
//! the window out grew it to about 79 MB.
//!
//! Everything here runs at the `App` level. Views call in through
//! `cx.defer`, because these functions update the launcher's window and an
//! entity cannot be updated inside its own update.
//!
//! What outlives the window (the kept query, the recent characters) is
//! the process-wide `LauncherSession` model; this module applies its rules
//! when the window shows, hides and dismisses.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{AnyWindowHandle, App, Entity, Global, WindowHandle};
use torchsnap_base::time::local_time;
use torchsnap_control::host::StatusReport;
use torchsnap_control::snapshot::LauncherSnapshot;
use torchsnap_platform::MainThreadPlatform;

use super::Launcher;
use super::mascot_lifecycle;
use super::remote;
use super::snow;
use crate::app::app_state::AppState;
use crate::mascot::figure;
use crate::models::gadgets::GadgetsModel;
use crate::models::launcher_session::LauncherSession;
use crate::models::settings::SettingsModel;
use crate::ports::launcher::LauncherPort;
use crate::services::interaction::InteractionCounter;
use crate::services::launcher_jobs::LauncherJobs;
use crate::services::location::TimezoneCoordinates;
use crate::shell::registry::LauncherControl;
use crate::shell::spec::{OpenRequest, WindowId};
use crate::shell::{fade, registry};

/// What the launcher reads from outside its window: its port, the
/// process-wide session and the models.
pub struct LauncherServices {
    pub port: Arc<dyn LauncherPort>,
    /// The port's calls that run gadget code or decode untrusted bytes.
    pub jobs: LauncherJobs,
    pub session: Entity<LauncherSession>,
    pub settings: Entity<SettingsModel>,
    /// Where the launcher reads which gadgets have a problem.
    pub gadgets: Entity<GadgetsModel>,
}

impl Global for LauncherServices {}

impl LauncherServices {
    pub fn new(
        port: Arc<dyn LauncherPort>,
        session: Entity<LauncherSession>,
        settings: Entity<SettingsModel>,
        gadgets: Entity<GadgetsModel>,
    ) -> Self {
        Self {
            jobs: LauncherJobs::new(port.clone()),
            port,
            session,
            settings,
            gadgets,
        }
    }

    /// The services of a test that does not look at gadgets: the model
    /// lists none.
    #[cfg(any(test, feature = "test-support"))]
    pub fn without_gadgets(
        port: Arc<dyn LauncherPort>,
        session: Entity<LauncherSession>,
        settings: Entity<SettingsModel>,
        cx: &mut App,
    ) -> Self {
        use crate::test_support::gadgets::{FakeGadgets, gadgets_model};
        let gadgets = gadgets_model(FakeGadgets::new(Vec::new()), settings.clone(), cx);
        Self::new(port, session, settings, gadgets)
    }

    /// Runs the jobs on GPUI's test executor, which a test steps itself.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn on_test_executor(mut self) -> Self {
        self.jobs = self.jobs.on_test_executor();
        self
    }
}

pub fn services(cx: &App) -> &LauncherServices {
    cx.global::<LauncherServices>()
}

/// The count of the user's interactions with the launcher. Tests that never
/// start the app get a count of their own.
pub fn interaction(cx: &mut App) -> InteractionCounter {
    cx.default_global::<InteractionCounter>().clone()
}

/// Dismisses the launcher for an action that started in `window`, when
/// that window is still the open one. A late result must not hide a
/// launcher the user opened since: every show is a new window.
pub fn dismiss_if_current(window: AnyWindowHandle, cx: &mut App) {
    if launcher_window(cx).map(AnyWindowHandle::from) == Some(window) {
        dismiss(cx);
    }
}

/// The launcher is visible exactly while its window exists.
pub fn is_visible(cx: &App) -> bool {
    registry::is_open(WindowId::Launcher, cx)
}

/// The view of the launcher window while one exists.
pub fn launcher_window(cx: &App) -> Option<WindowHandle<Launcher>> {
    registry::window_handle::<Launcher>(cx)
}

/// When a focus loss last hid the launcher, until a toggle uses it up.
struct FocusLossHide(Instant);

impl Global for FocusLossHide {}

/// Hides the launcher because it lost the focus, and notes when.
pub fn dismiss_after_focus_loss(cx: &mut App) {
    let now = cx.background_executor().now();
    cx.set_global(FocusLossHide(now));
    dismiss(cx);
}

/// Whether this toggle is the press that took the focus, which has hidden
/// the launcher already. The note is used up either way, so the next toggle
/// shows the launcher.
fn follows_a_focus_loss(cx: &mut App) -> bool {
    if !cx.has_global::<FocusLossHide>() {
        return false;
    }
    let FocusLossHide(hidden_at) = cx.remove_global::<FocusLossHide>();
    let since_hide = cx.background_executor().now().duration_since(hidden_at);
    let grace = MainThreadPlatform::current().map_or(Duration::ZERO, |platform| {
        platform.overlay.focus_loss_toggle_grace()
    });
    log::debug!(
        since_hide_ms = since_hide.as_millis() as u64, grace_ms = grace.as_millis() as u64; "Got a toggle {} ms after a focus loss hid the launcher, where {} ms count as the same press",
        since_hide.as_millis(),
        grace.as_millis()
    );
    since_hide < grace
}

pub fn toggle(cx: &mut App) {
    if is_visible(cx) {
        dismiss(cx);
    } else if !follows_a_focus_loss(cx) {
        show(cx);
    }
}

/// Opens the launcher on the work area of the screen under the cursor and
/// makes it key without activating the app. The tray, the control channel
/// and the hotkey all open it through the registry, so the window itself
/// prepares what a show needs (`WindowSpec::before_open`, `build`).
pub fn show(cx: &mut App) {
    // `open` logs a failure itself.
    torchsnap_base::best_effort::discard(
        registry::open(OpenRequest::Launcher, cx),
        "open logs its own failure",
    );
}

/// The query the session kept for the window that opens next.
pub fn take_pending_query(cx: &mut App) -> Option<String> {
    let session_model = cx.try_global::<LauncherServices>()?.session.clone();
    session_model.update(cx, |session, _| session.take_query())
}

/// Hides the window, fading it out first. Without `reset` the window's
/// query goes to the session for the next show. Returns whether the
/// launcher was visible. The fading window keeps what it showed, view
/// included, and takes no input; a show before it is gone removes it and
/// opens a new window.
fn hide_window(reset: bool, cx: &mut App) -> bool {
    let Some(handle) = launcher_window(cx) else {
        return false;
    };
    // Hiding is an interaction too: a gadget's late dismiss or message
    // carries the number of an interaction from before the launcher left.
    interaction(cx).bump();
    // The update fails only when the window is already gone, and then
    // there is no query left to keep.
    let (query, shown) = handle
        .update(cx, |launcher, window, cx| {
            (
                launcher.snapshot(false, window, cx).query,
                launcher.mascot.clone(),
            )
        })
        .ok()
        .unzip();
    // The window is released only when the effects of this update are
    // flushed, which a show in the same turn would not wait for: its draw
    // has to avoid this character already.
    if let Some(shown) = shown.flatten() {
        mascot_lifecycle::remember(&shown, cx);
    }
    fade::close_faded(WindowId::Launcher, cx);
    if !reset && let Some(query) = query {
        let session_model = services(cx).session.clone();
        session_model.update(cx, |session, cx| session.keep_query(query, cx));
    }
    true
}

/// Hides the launcher and resets it for the next show: empty query, first
/// row, no error. A query kept for the next show is dropped too, as the
/// control channel's `dismiss` expects.
pub fn dismiss(cx: &mut App) {
    let session_model = services(cx).session.clone();
    session_model.update(cx, |session, cx| session.clear_query(cx));
    hide_window(true, cx);
}

/// Hides without resetting (control channel `hide`); the next show starts
/// with the query the launcher had.
pub fn hide(cx: &mut App) {
    hide_window(false, cx);
}

// =========================================================
// Control channel
// =========================================================

pub fn status(cx: &mut App) -> StatusReport {
    let focused = launcher_window(cx)
        .and_then(|handle| {
            handle
                .update(cx, |_, window, _| window.is_window_active())
                .ok()
        })
        .unwrap_or(false);
    StatusReport {
        visible: is_visible(cx),
        focused: is_visible(cx) && focused,
        ready: true,
    }
}

/// Types `text` into the launcher. Without a window it waits for the next
/// show.
pub fn set_query(text: String, cx: &mut App) {
    match launcher_window(cx) {
        Some(handle) => {
            torchsnap_ui::released::ignore_released(handle.update(cx, |launcher, window, cx| {
                launcher.set_query(&text, window, cx)
            }));
        }
        None => {
            let session_model = services(cx).session.clone();
            session_model.update(cx, |session, cx| session.keep_query(text, cx));
        }
    }
}

/// What the control channel's `snapshot` answers: the open window's own
/// snapshot, the one `window.snapshot` returns, or the state the next
/// show will start from when there is no window.
pub fn snapshot(cx: &mut App) -> LauncherSnapshot {
    let snapshot = registry::snapshot(WindowId::Launcher, cx)
        .ok()
        .and_then(|value| serde_json::from_value(value).ok());
    let pending = services(cx)
        .session
        .read(cx)
        .kept_query()
        .unwrap_or_default()
        .to_owned();
    snapshot.unwrap_or_else(|| LauncherSnapshot {
        query: pending,
        searching: false,
        results: Vec::new(),
        selected_index: None,
        inline_view: None,
        inline_view_selected: false,
        gadget_view: None,
        content_visible: false,
        input_focused: false,
    })
}

// =========================================================
// Registration
// =========================================================

/// Sets up the launcher over `port`: its session, the mascot lifecycle,
/// its opener and the controls the control channel and the host use, and
/// its key bindings.
///
/// Environment, for screenshots and benchmarks without a key press:
/// `TORCHSNAP_GPUI_SHOW=1` shows the launcher 300 ms after start,
/// `TORCHSNAP_GPUI_QUERY=<text>` types `<text>` into it.
pub fn init(
    port: Arc<dyn LauncherPort>,
    launcher_session: Entity<LauncherSession>,
    settings: Entity<SettingsModel>,
    gadgets: Entity<GadgetsModel>,
    cx: &mut App,
) {
    cx.set_global(LauncherServices::new(
        port,
        launcher_session,
        settings.clone(),
        gadgets,
    ));
    let mascots = figure::open_store(cx.global::<AppState>().platform.resources.as_ref());
    let time_zones = Arc::new(
        mascots
            .as_deref()
            .map(TimezoneCoordinates::of)
            .unwrap_or_default(),
    );
    snow::init(
        settings,
        time_zones.clone(),
        || local_time(SystemTime::now()),
        cx,
    );
    mascot_lifecycle::init(mascots, time_zones, cx);
    registry::register::<Launcher>(cx);
    registry::register_launcher_control(
        LauncherControl {
            show,
            hide,
            toggle,
            dismiss,
            set_query,
            press_key: remote::press_key,
            select: remote::select,
            run: remote::run,
            status,
            snapshot,
        },
        cx,
    );
    if std::env::var_os("TORCHSNAP_GPUI_SHOW").is_some() {
        show_on_start(cx);
    }
}

fn show_on_start(cx: &mut App) {
    // A developer hook: a variable that is unset or not UTF-8 means no query.
    let query = std::env::var("TORCHSNAP_GPUI_QUERY").ok();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(300))
            .await;
        cx.update(|cx| {
            show(cx);
            // A launcher that is still being created gets the query from
            // the session when it is built.
            if let Some(query) = query {
                set_query(query, cx);
            }
        });
    })
    .detach();
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
