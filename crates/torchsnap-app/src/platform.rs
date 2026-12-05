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
use crate::single_instance;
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
    let main_thread = cx.try_global::<MainThread>().cloned();
    let launch_target = main_thread.clone();
    let sinks = PlatformSinks {
        on_hotkey: Arc::new(move |id| press.press(id)),
        on_launch: Arc::new(move |launch| match &launch_target {
            Some(main_thread) => {
                let action = single_instance::route(&launch);
                main_thread.post(move |cx| single_instance::deliver(action, cx));
            }
            None => log::warn!("a forwarded launch arrived before the main thread queue"),
        }),
        // The status item calls from inside an AppKit callback, so the
        // click only queues its work for the foreground.
        on_tray: Arc::new(move |event| match &main_thread {
            Some(main_thread) => main_thread.post(move |cx| tray::handle(event, cx)),
            None => log::warn!("a tray event arrived before the main thread queue"),
        }),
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
