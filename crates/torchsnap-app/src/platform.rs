// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Builds the platform services with the app's sinks.

use std::sync::Arc;

use gpui::{App, Global};
use torchsnap_platform::{MainThreadPlatform, Platform, PlatformSinks};

use crate::adapters::host_services::HotkeyHandlers;
use crate::app_state::AppState;
use crate::bridge::main_thread::MainThread;
use crate::tray;

/// The hotkey handlers the press sink runs, shared with the host
/// services adapter that registers them.
pub struct Hotkeys(pub Arc<HotkeyHandlers>);

impl Global for Hotkeys {}

/// Builds `Platform` into `AppState` and installs `MainThreadPlatform`
/// for the main thread.
pub fn init(cx: &mut App) {
    let handlers = Arc::new(HotkeyHandlers::default());
    let press = handlers.clone();
    let main_thread = cx.global::<MainThread>().clone();
    // TODO: route forwarded launches to the main thread (F8a).
    let sinks = PlatformSinks {
        on_hotkey: Arc::new(move |id| press.press(id)),
        // The status item calls from inside an AppKit callback, so the
        // click only queues its work for the foreground.
        on_tray: Arc::new(move |event| main_thread.post(move |cx| tray::handle(event, cx))),
        ..PlatformSinks::discard()
    };
    let (platform, main_thread) = build(&sinks);
    main_thread.install();
    cx.set_global(Hotkeys(handlers));
    cx.set_global(AppState {
        platform,
        on_quit: None,
    });
}

#[cfg(target_os = "macos")]
fn build(sinks: &PlatformSinks) -> (Platform, MainThreadPlatform) {
    let platform = torchsnap_platform::macos::platform(sinks);
    let main_thread = torchsnap_platform::macos::main_thread(sinks).unwrap_or_else(|error| {
        log::error!("{error}");
        MainThreadPlatform::unsupported()
    });
    (platform, main_thread)
}

#[cfg(not(target_os = "macos"))]
fn build(_sinks: &PlatformSinks) -> (Platform, MainThreadPlatform) {
    (Platform::unsupported(), MainThreadPlatform::unsupported())
}
