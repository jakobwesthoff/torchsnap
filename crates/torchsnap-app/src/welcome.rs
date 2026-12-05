// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The welcome as the rest of the app sees it: opening it at start when
//! its revision was not seen, and finishing it.
//!
//! The welcome ends in two ways, both through here: the "Open the
//! launcher" link of the last page, and the launcher shortcut pressed
//! while that page shows. Finishing stores the update answer and the seen
//! revision, closes the window, shows the launcher and tells the update
//! schedule how long to wait before its first automatic check. Quitting
//! earlier stores nothing, so the welcome opens again at the next start.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global};
use serde_json::Value;
use torchsnap_updates::welcome::{
    AUTOMATIC_CHECKS_KEY, Finish, SEEN_REVISION_KEY, WELCOME_REVISION, welcome_due,
};

use crate::app_state;
use crate::ports::welcome::WelcomePort;
use crate::shell::registry;
use crate::shell::spec::{OpenRequest, WindowId};

/// Runs when the welcome finished, with how long the first automatic
/// update check waits. `None` means the user turned checks off.
type OnFinished = Rc<dyn Fn(Option<Duration>, &mut App)>;

struct Service {
    port: Arc<dyn WelcomePort>,
    on_finished: Option<OnFinished>,
    /// The welcome opened at start and has not finished yet.
    pending: bool,
}

impl Global for Service {}

/// Makes the welcome's port known to the window and to the launcher
/// shortcut's handler.
pub fn init(port: Arc<dyn WelcomePort>, cx: &mut App) {
    cx.set_global(Service {
        port,
        on_finished: None,
        pending: false,
    });
}

/// The port the window talks to. Panics before [`init`], when no welcome
/// window can exist.
pub fn port(cx: &App) -> Arc<dyn WelcomePort> {
    cx.global::<Service>().port.clone()
}

/// Opens the welcome window when its revision was not seen yet (start
/// step 21).
pub fn maybe_open(cx: &mut App) {
    let stored = app_state::models(cx)
        .settings
        .read(cx)
        .get_raw(SEEN_REVISION_KEY)
        .cloned();
    if !welcome_due(stored.as_ref()) {
        return;
    }
    // A refusal is logged by the registry. The welcome then stays unseen
    // and comes back at the next start.
    if registry::open(OpenRequest::Welcome, cx).is_ok() {
        cx.global_mut::<Service>().pending = true;
    }
}

/// Registers what runs when the welcome finishes. The update schedule
/// uses it to start its first automatic check.
pub fn on_finished(hook: impl Fn(Option<Duration>, &mut App) + 'static, cx: &mut App) {
    cx.global_mut::<Service>().on_finished = Some(Rc::new(hook));
}

/// Whether the welcome opened at start and is still open. The update
/// schedule holds its first check back while this is true.
pub fn is_pending(cx: &App) -> bool {
    cx.try_global::<Service>()
        .is_some_and(|service| service.pending)
}

/// Runs the finished hook, as finishing does.
fn announce(first_check: Option<Duration>, cx: &mut App) {
    let on_finished = {
        let service = cx.global_mut::<Service>();
        service.pending = false;
        service.on_finished.clone()
    };
    if let Some(on_finished) = on_finished {
        on_finished(first_check, cx);
    }
}

/// Marks the welcome as opened at start, for tests of what waits on it.
#[cfg(test)]
pub(crate) fn set_pending(cx: &mut App) {
    cx.global_mut::<Service>().pending = true;
}

/// Finishes without a window, for tests of what waits on the welcome.
#[cfg(test)]
pub(crate) fn announce_finished(first_check: Option<Duration>, cx: &mut App) {
    announce(first_check, cx);
}

/// The "Open the launcher" link. Returns whether the welcome finished:
/// it does not before the last page.
pub fn finish_from_link(cx: &mut App) -> bool {
    let finish = port(cx).finish();
    carry_out(finish, cx)
}

/// The launcher shortcut was pressed. Returns whether the press finished
/// the welcome, in which case it must not toggle the launcher too.
pub fn launcher_shortcut_pressed(cx: &mut App) -> bool {
    let Some(service) = cx.try_global::<Service>() else {
        return false;
    };
    let finish = service.port.launcher_shortcut_pressed();
    carry_out(finish, cx)
}

/// Does what finishing asks of the app, if `finish` is one. Returns
/// whether it was.
fn carry_out(finish: Option<Finish>, cx: &mut App) -> bool {
    let Some(finish) = finish else {
        return false;
    };

    // The answers go through the settings model, the one writer of
    // `settings.json`, so its mirror knows them. Flushing writes them now
    // instead of after the quiet period.
    let settings = app_state::models(cx).settings;
    settings.update(cx, |settings, cx| {
        settings.set_raw(
            AUTOMATIC_CHECKS_KEY,
            Value::Bool(finish.automatic_checks),
            cx,
        );
        settings.set_raw(SEEN_REVISION_KEY, Value::from(WELCOME_REVISION), cx);
        settings.flush(cx);
    });

    registry::force_close(WindowId::Welcome, cx);
    if let Some(launcher) = registry::launcher_control(cx) {
        (launcher.show)(cx);
    }

    announce(finish.first_check_delay(), cx);
    true
}

#[cfg(test)]
#[path = "welcome_tests.rs"]
mod tests;
