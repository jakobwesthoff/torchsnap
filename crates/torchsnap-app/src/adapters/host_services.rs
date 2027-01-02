// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `SystemServices` and `ShellServices` for core: the platform's opener
//! and clipboard, the launcher shortcut and the gadgets' global shortcuts.
//!
//! The platform's `Hotkeys` reports presses by id only. The id to handler
//! map lives here in [`HotkeyHandlers`], which the press sink and this
//! adapter share. A press runs its handler on core's blocking pool: a
//! gadget's handler runs gadget code, which must not run on the main
//! thread, where a host call that asks the main thread would wait for
//! itself.
//!
//! How each method reaches its target: opener and clipboard call the
//! platform on the calling thread; a system action and a dark mode change
//! run on a thread of their own; windows and quit are posted to the main
//! thread; `register_shortcuts` registers directly on the main thread and
//! asks it from anywhere else.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};
use torchsnap_base::error::SharedError;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::permissions::{LaunchableKind, SystemAction};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

use gpui::PathPromptOptions;
use tokio::task::JoinHandle;
use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, OnChange, WatchHandle, WriteMarks,
};
use torchsnap_gadget_services::host_api::host::OpenLimit as HostOpenLimit;
use torchsnap_gadget_services::host_api::host::{
    HostError, HostLaunchable, PickedPath, ShellServices, ShortcutRegistration, SystemServices,
};
use torchsnap_platform::{
    HotkeyBinding, HotkeyId, MainThreadPlatform, OpenLimit, Platform, PlatformError,
};

use super::clipboard;
use super::launchables::PlatformLaunchables;
use super::system::PlatformSystemActions;
use crate::bridge::main_thread::MainThread;
use crate::services::interaction::InteractionCounter;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;

/// What each registered hotkey does when pressed.
#[derive(Default)]
pub struct HotkeyHandlers {
    handlers: Mutex<HashMap<HotkeyId, Arc<dyn Fn() + Send + Sync>>>,
}

impl HotkeyHandlers {
    /// Runs the handler of `id` on core's blocking pool, if one is
    /// registered. The handle is for tests; the press sink drops it.
    pub fn press(&self, id: HotkeyId) -> Option<JoinHandle<()>> {
        let handler = self.lock().get(&id).cloned()?;
        Some(torchsnap_base::runtime::spawn_blocking(move || handler()))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<HotkeyId, Arc<dyn Fn() + Send + Sync>>> {
        // A handler that panicked while the map was locked cannot leave it
        // half-written: inserts and clears are single calls.
        self.handlers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct GpuiHostServices {
    main_thread: MainThread,
    platform: Platform,
    hotkeys: Arc<HotkeyHandlers>,
    interactions: InteractionCounter,
    launchables: Arc<PlatformLaunchables>,
}

impl GpuiHostServices {
    pub fn new(
        main_thread: MainThread,
        platform: Platform,
        hotkeys: Arc<HotkeyHandlers>,
        interactions: InteractionCounter,
        launchables: Arc<PlatformLaunchables>,
    ) -> Self {
        Self {
            main_thread,
            platform,
            hotkeys,
            interactions,
            launchables,
        }
    }
}

/// Registers `registrations` with the platform and remembers their
/// handlers. Runs on the main thread.
fn replace_hotkeys(
    platform: Option<MainThreadPlatform>,
    handlers: &HotkeyHandlers,
    registrations: Vec<ShortcutRegistration>,
) -> BTreeMap<String, SharedError> {
    let Some(platform) = platform else {
        return registrations
            .into_iter()
            .map(|registration| {
                (
                    registration.settings_key,
                    SharedError::msg("no main-thread platform services"),
                )
            })
            .collect();
    };
    let mut map = handlers.lock();
    map.clear();
    let bindings = registrations
        .into_iter()
        .map(|registration| {
            map.insert(registration.shortcut.id(), registration.on_press);
            HotkeyBinding {
                key: registration.settings_key,
                accelerator: registration.shortcut,
            }
        })
        .collect();
    drop(map);
    platform
        .hotkeys
        .replace(bindings)
        .into_iter()
        .map(|(key, error)| (key, refusal(error)))
        .collect()
}

/// What Settings shows for a refused shortcut: the OS's reason without
/// the platform call's name, or the error itself when it has no cause.
fn refusal(error: PlatformError) -> SharedError {
    match error {
        PlatformError::Failed { source, .. } => {
            SharedError::from(anyhow::Error::from_boxed(source))
        }
        other => SharedError::new(other),
    }
}

/// Core's open limit in the platform's terms: the same deadline and the
/// same cancel flag.
pub(super) fn platform_limit(limit: &HostOpenLimit) -> OpenLimit {
    let HostOpenLimit { deadline, cancel } = limit;
    OpenLimit {
        deadline: *deadline,
        cancel: cancel.clone(),
    }
}

impl SystemServices for GpuiHostServices {
    fn open_url(&self, url: &str, limit: &HostOpenLimit) -> Result<(), HostError> {
        self.platform
            .opener
            .open_url(url, &platform_limit(limit))
            .map_err(|error| HostError::OpenUrl(error.into()))
    }
    fn open_path(&self, path: &str, limit: &HostOpenLimit) -> Result<(), HostError> {
        self.platform
            .opener
            .open_path(Path::new(path), &platform_limit(limit))
            .map_err(|error| HostError::OpenPath(error.into()))
    }
    fn reveal_path(&self, path: &str, limit: &HostOpenLimit) -> Result<(), HostError> {
        self.platform
            .opener
            .reveal_path(Path::new(path), &platform_limit(limit))
            .map_err(|error| HostError::RevealPath(error.into()))
    }

    fn write_clipboard(
        &self,
        contents: Vec<ClipContent>,
        marks: &WriteMarks,
    ) -> Result<(), HostError> {
        clipboard::write(self.platform.clipboard.as_ref(), contents, marks)
            .map_err(|error| HostError::Clipboard(error.into()))
    }

    fn watch_clipboard(&self, on_change: OnChange) -> Result<WatchHandle, HostError> {
        clipboard::watch(self.platform.clipboard.as_ref(), on_change)
            .map_err(|error| HostError::ClipboardWatch(error.into()))
    }
    fn system_actions(&self) -> Vec<SystemAction> {
        PlatformSystemActions::new(&self.platform).offered()
    }

    fn start_system_action(
        &self,
        action: SystemAction,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>> {
        PlatformSystemActions::new(&self.platform).start(action)
    }

    fn dark_mode(&self) -> Option<bool> {
        PlatformSystemActions::new(&self.platform).dark_mode()
    }

    fn start_set_dark_mode(
        &self,
        enabled: bool,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>> {
        PlatformSystemActions::new(&self.platform).start_set_dark_mode(enabled)
    }

    fn start_list_launchables(
        &self,
        kind: LaunchableKind,
        icon_drawn: Box<dyn Fn() + Send>,
    ) -> tokio::sync::oneshot::Receiver<Result<Vec<HostLaunchable>, HostError>> {
        self.launchables.start_list(kind, icon_drawn)
    }

    fn open_launchable(
        &self,
        kind: LaunchableKind,
        id: &str,
        limit: &HostOpenLimit,
    ) -> Result<(), HostError> {
        self.launchables.open(kind, id, &platform_limit(limit))
    }

    fn launchable_icon(&self, reference: &str) -> Option<EntryIcon> {
        self.launchables.icon(reference)
    }
}

impl ShellServices for GpuiHostServices {
    fn pick_file(&self, prompt: &str) -> tokio::sync::oneshot::Receiver<PickedPath> {
        let (answer, panel) = tokio::sync::oneshot::channel();
        let prompt = prompt.to_owned();
        // The panel belongs to the foreground. The task that waits for its
        // answer runs there too and hands the answer to the caller's
        // channel, which may be gone by then.
        self.main_thread.post(move |cx| {
            let chosen = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(prompt.into()),
            });
            cx.spawn(async move |_| {
                let outcome = match chosen.await {
                    Ok(Ok(chosen)) => Ok(chosen.and_then(|paths| paths.into_iter().next())),
                    Ok(Err(error)) => Err(HostError::PickFile(error.into())),
                    Err(_) => Err(HostError::PickFile(
                        "the panel closed without an answer".into(),
                    )),
                };
                torchsnap_base::best_effort::discard(
                    answer.send(outcome),
                    "the gadget may have stopped waiting",
                );
            })
            .detach();
        });
        panel
    }

    fn quit(&self) {
        self.main_thread.post(crate::app::app_state::quit);
    }

    fn show_settings(&self, gadget_id: Option<&GadgetId>) {
        let section = gadget_id.map(GadgetId::to_string);
        self.main_thread.post(move |cx| {
            // `open` logs a failure itself.
            torchsnap_base::best_effort::discard(
                registry::open(OpenRequest::Settings { section }, cx),
                "open logs its own failure",
            );
        });
    }
    fn show_devtools(&self) {
        self.main_thread.post(|cx| {
            // A refusal is logged by the registry: the console opens only
            // while its setting is on.
            torchsnap_base::best_effort::discard(
                registry::open(crate::shell::spec::OpenRequest::Console, cx),
                "open logs its own failure",
            );
        });
    }
    fn check_for_updates(&self) {
        self.main_thread.post(crate::app::update::check_for_updates);
    }
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &GadgetId,
        request: torchsnap_gadget_services::host_api::commands::types::ViewRequest,
    ) {
        let gadget = gadget_id.clone();
        self.main_thread.post(move |cx| {
            crate::windows::launcher::show_with_view(gadget, request, cx);
        });
    }

    fn on_launcher_shortcut(&self) {
        self.main_thread
            .post(crate::windows::welcome::lifecycle::toggle_launcher);
    }

    /// Core calls this on the main thread during start and from its
    /// tokio threads afterwards. A platform without global shortcuts
    /// registers none and refuses none: the user binds a desktop
    /// shortcut to the executable instead, and a refusal per key would
    /// only show and log problems that cannot be fixed in the app.
    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> Result<BTreeMap<String, SharedError>, HostError> {
        if !self.platform.features.global_shortcut {
            return Ok(BTreeMap::new());
        }
        if self.main_thread.is_current() {
            return Ok(replace_hotkeys(
                MainThreadPlatform::current(),
                &self.hotkeys,
                registrations,
            ));
        }
        let handlers = self.hotkeys.clone();
        self.main_thread
            .ask(move |_| replace_hotkeys(MainThreadPlatform::current(), &handlers, registrations))
            .map_err(|error| HostError::Shortcuts(Box::new(error)))
    }

    fn interaction_stamp(&self) -> Option<UserStamp> {
        Some(self.interactions.bump())
    }

    fn apply_gadget_effects(
        &self,
        gadget_id: &GadgetId,
        stamp: Option<UserStamp>,
        effects: Vec<torchsnap_gadget_services::host_api::commands::types::Effect>,
    ) {
        let gadget_id = gadget_id.clone();
        self.main_thread.post(move |cx| {
            crate::windows::launcher::apply_gadget_effects(&gadget_id, stamp, effects, cx);
        });
    }
}

#[cfg(test)]
#[path = "host_services_tests.rs"]
mod tests;
