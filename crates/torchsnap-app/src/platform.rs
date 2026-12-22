// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Builds the platform services with the app's sinks.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Application, Global};
use torchsnap_base::app_dirs::test_instance_from_env;
use torchsnap_gadget_services::caps::CommandProfile;
use torchsnap_platform::{
    AppActivation, MainThreadPlatform, Platform, PlatformResult, PlatformSinks, SingleInstance,
    SystemAppearance,
};
use torchsnap_ui::theme::Theme;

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
    let appearance_target = main_thread.clone();
    let sinks = PlatformSinks {
        on_hotkey: Arc::new(move |id| {
            press.press(id);
        }),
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
    };
    let (platform, mut main_thread) = native::build(&sinks, cx);
    // The start steps run `main_thread` before this one, so the queue is
    // there.
    watch_reduce_motion(&platform.appearance, appearance_target);
    // A refused flag stops the start in the next step, before anything
    // registers a hotkey.
    let test_instance = test_instance_from_env();
    if alerts_isolated(&test_instance) {
        main_thread.alerts = Rc::new(torchsnap_platform::unsupported::Unsupported);
    }
    if test_instance.unwrap_or(false) {
        isolate_from_the_desktop(&mut main_thread);
    }
    announce_to_window_managers(main_thread.activation.clone(), cx);
    main_thread.install();
    install_app_services(platform, handlers, cx);
}

/// The globals the app's windows and models read, which no start step after
/// this one installs: the hotkey handlers, the app state, the pool of the
/// blocking calls and the surface of GPUI's application object.
pub(crate) fn install_app_services(
    platform: Platform,
    handlers: Arc<HotkeyHandlers>,
    cx: &mut App,
) {
    cx.set_global(Hotkeys(handlers));
    cx.set_global(AppState::new(platform));
    cx.set_global(crate::models::app_pool::AppPool::core());
    cx.set_global(crate::shell::surface::Surface::gpui());
}

/// Registers the colour emoji font of the install, which Linux draws
/// emoji with. An install without the file, or one the text system
/// refuses, logs one line and starts without emoji.
#[cfg(target_os = "linux")]
pub(crate) fn load_emoji_font(cx: &mut App) {
    let resources = Arc::clone(&cx.global::<AppState>().platform.resources);
    register_emoji_font(resources.as_ref(), |path| {
        torchsnap_ui::assets::load_emoji_font(cx, path)
    });
}

/// [`load_emoji_font`] with the registration as `register`, which gets the
/// path the resources name for the font.
#[cfg(target_os = "linux")]
fn register_emoji_font(
    resources: &dyn torchsnap_platform::Resources,
    register: impl FnOnce(&std::path::Path) -> gpui::Result<()>,
) {
    let Some(path) = resources.resolve(torchsnap_platform::ResourceName::EmojiFont) else {
        log::warn!("the install has no emoji font, so emoji draw as blank space");
        return;
    };
    if let Err(error) = register(&path) {
        log::warn!("{error:#}, so emoji draw as blank space");
    }
}

/// How long the app stays Regular. yabai notices the switch to Regular
/// from a notification and reads the policy when it handles it, so a
/// switch back within the same run loop turn goes unseen (measured: 0 ms
/// and 1 ms fail, 10 ms to 100 ms succeed).
const REGULAR_DURATION: Duration = Duration::from_millis(100);

/// The app runs as an Accessory app from the first moment
/// (`start_accessory`), and tiling window managers such as yabai only
/// attach to apps they have seen as Regular. Windows of an app they never attached to stay unmanaged, so
/// the app is Regular for [`REGULAR_DURATION`] before it drops back to
/// Accessory. With "Show in Dock" on it stays Regular: the phase ends in
/// the state `dock::shown` holds, which `dock::init` sets while the phase
/// runs.
fn announce_to_window_managers(activation: Rc<dyn AppActivation>, cx: &mut App) {
    activation.set_regular_activation(true);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(REGULAR_DURATION).await;
        cx.update(|cx| activation.set_regular_activation(crate::dock::shown(cx)));
    })
    .detach();
}

/// A test instance runs next to the user's own Torchsnap, so it takes no
/// global shortcut from it: every registration is refused and reported as
/// a failed key.
fn isolate_from_the_desktop(main_thread: &mut MainThreadPlatform) {
    main_thread.hotkeys = Rc::new(torchsnap_platform::unsupported::Unsupported);
}

/// Whether alerts stay off: for a test instance and also for a refused
/// one (the flag without a profile), because a refused instance fails to
/// start, which is when an alert would open and wait for a click nobody
/// makes.
fn alerts_isolated(test_instance: &anyhow::Result<bool>) -> bool {
    test_instance.as_ref().map_or(true, |on| *on)
}

/// Sets how `application` starts, before its run loop does. On macOS that
/// is the Accessory policy: no Dock icon and no menu bar, like the Tauri
/// build (ADR 0004). `init` then shows the app as Regular for a moment so
/// window managers attach to it. Elsewhere `application` starts as it is.
/// Only macOS has an activation policy to hold back: on Linux, GPUI's
/// headless means no display server at all, and the app has no code that
/// switches to windowed later.
pub fn start_accessory(application: Application) -> Application {
    native::start_accessory(application)
}

// =========================================================
// Single instance
// =========================================================

/// The single-instance service of this process, for the guard, which runs
/// before the application and the sinks exist. `init` later attaches the
/// sinks to the same service.
pub fn single_instance() -> PlatformResult<Arc<dyn SingleInstance>> {
    native::single_instance()
}

/// The control socket of this process, in the run directory of its
/// single-instance endpoint.
pub fn control_socket() -> PathBuf {
    native::control_socket()
}

/// What running a gadget's program differs in on this system. `home` is
/// the user's home folder.
pub fn command_profile(home: &Path) -> CommandProfile {
    native::command_profile(home)
}

// =========================================================
// Composition
// =========================================================

/// The platform crate's implementation for the system the app is built
/// for. The app picks one by target here and nowhere else, for exactly
/// macOS and Linux: it is not built for other systems (ADR 65).
#[cfg(target_os = "macos")]
mod native {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use gpui::{App, Application, WindowingRequest};
    use torchsnap_base::error::Chain;
    use torchsnap_gadget_services::caps::CommandProfile;
    use torchsnap_platform::macos::appearance::MacAppearance;
    use torchsnap_platform::unix::single_instance;
    use torchsnap_platform::{
        MainThreadPlatform, Platform, PlatformResult, PlatformSinks, SingleInstance,
        SystemAppearance,
    };

    pub(super) fn single_instance() -> PlatformResult<Arc<dyn SingleInstance>> {
        Ok(single_instance::process_instance()?)
    }

    pub(super) fn control_socket() -> PathBuf {
        single_instance::control_socket()
            .expect("the guard ended the process when it found no run directory")
    }

    pub(super) fn command_profile(_home: &Path) -> CommandProfile {
        CommandProfile::macos(std::env::temp_dir())
    }

    pub(super) fn build(sinks: &PlatformSinks, _cx: &App) -> (Platform, MainThreadPlatform) {
        let platform = torchsnap_platform::macos::platform(sinks);
        let main_thread = torchsnap_platform::macos::main_thread(sinks).unwrap_or_else(|error| {
            log::error!("{}", Chain(&error));
            MainThreadPlatform::unsupported()
        });
        (platform, main_thread)
    }

    /// The appearance service on its own, for the theme step, which runs
    /// before `init` has the sinks. `macos::platform` would attach the
    /// single-instance service to them and hand it the launches it buffered.
    pub(super) fn appearance() -> Arc<dyn SystemAppearance> {
        Arc::new(MacAppearance::new())
    }

    pub(super) fn start_accessory(application: Application) -> Application {
        application.with_windowing(WindowingRequest::Headless)
    }
}

#[cfg(target_os = "linux")]
mod native {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use gpui::{App, Application};
    use torchsnap_gadget_services::caps::CommandProfile;
    use torchsnap_platform::linux::{DisplayServer, LinuxSession};
    use torchsnap_platform::unix::single_instance;
    use torchsnap_platform::{
        Clipboard, MainThreadPlatform, Platform, PlatformResult, PlatformSinks, SingleInstance,
        SystemAppearance,
    };

    use crate::adapters::clipboard::GpuiClipboard;
    use crate::bridge::main_thread::MainThread;

    pub(super) fn single_instance() -> PlatformResult<Arc<dyn SingleInstance>> {
        Ok(single_instance::process_instance()?)
    }

    pub(super) fn control_socket() -> PathBuf {
        single_instance::control_socket()
            .expect("the guard ended the process when it found no run directory")
    }

    pub(super) fn command_profile(home: &Path) -> CommandProfile {
        let run_dir = single_instance::process_run_directory()
            .expect("the guard ended the process when it found no run directory");
        CommandProfile::linux(run_dir, home)
    }

    pub(super) fn build(sinks: &PlatformSinks, cx: &App) -> (Platform, MainThreadPlatform) {
        let server = display_server(cx.compositor_name());
        let session = LinuxSession::from_environment(server);
        let (mut platform, main_thread) = torchsnap_platform::linux::build(&session, sinks);
        if let Some(clipboard) = clipboard(server, cx.try_global::<MainThread>().cloned()) {
            platform.clipboard = clipboard;
        }
        (platform, main_thread)
    }

    /// The clipboard of GPUI's connection to `server`. Without a display
    /// server there is none, and the platform's own service keeps
    /// answering that it has no clipboard.
    pub(super) fn clipboard(
        server: DisplayServer,
        main_thread: Option<MainThread>,
    ) -> Option<Arc<dyn Clipboard>> {
        match server {
            DisplayServer::Wayland | DisplayServer::X11 => {
                Some(Arc::new(GpuiClipboard::new(main_thread?)))
            }
            DisplayServer::None => None,
        }
    }

    /// The display server GPUI's `compositor_name` names: `Wayland`, `X11`,
    /// or `headless` for none. The one place that reads the name.
    pub(super) fn display_server(compositor_name: &str) -> DisplayServer {
        match compositor_name {
            "Wayland" => DisplayServer::Wayland,
            "X11" => DisplayServer::X11,
            _ => DisplayServer::None,
        }
    }

    pub(super) fn appearance() -> Arc<dyn SystemAppearance> {
        Platform::unsupported().appearance
    }

    pub(super) fn start_accessory(application: Application) -> Application {
        application
    }
}

// =========================================================
// Reduce Motion
// =========================================================

/// Copies the system's Reduce Motion setting into the theme.
pub fn apply_reduce_motion(appearance: &dyn SystemAppearance, cx: &mut App) {
    Theme::set_reduce_motion(appearance.reduce_motion(), cx);
}

/// Keeps the theme's Reduce Motion in step with the system while the app
/// runs. The platform only signals a change. The read happens in the job
/// posted to the foreground, so it runs after the system has settled on
/// the new value, and one such job runs right away to catch a change made
/// since the theme step read the setting.
pub fn watch_reduce_motion(
    appearance: &Arc<dyn SystemAppearance>,
    main_thread: Option<MainThread>,
) {
    let Some(main_thread) = main_thread else {
        log::warn!("Reduce motion cannot be followed without the main thread queue");
        return;
    };
    let read_on_the_foreground = {
        let appearance = appearance.clone();
        let main_thread = main_thread.clone();
        move || {
            let appearance = appearance.clone();
            main_thread.post(move |cx| apply_reduce_motion(&*appearance, cx));
        }
    };
    appearance.watch_reduce_motion(Arc::new(read_on_the_foreground.clone()));
    read_on_the_foreground();
}

/// Reads Reduce Motion from the system and hands it to the theme. The
/// start step of the theme runs before [`init`] builds the services, so
/// this reads the system itself instead of going through `AppState`.
/// Later changes arrive through [`watch_reduce_motion`].
pub fn read_system_reduce_motion(cx: &mut App) {
    apply_reduce_motion(&*native::appearance(), cx);
}

/// Reads Reduce Motion again from the platform services in `AppState` and
/// hands it to the theme. A window that fades reads it every time it
/// opens, so the fade follows the setting even when the platform's change
/// signal came late. Without `AppState` there is no platform to ask and
/// the theme keeps its value.
pub fn sync_reduce_motion(cx: &mut App) {
    let Some(appearance) = cx
        .try_global::<AppState>()
        .map(|state| state.platform.appearance.clone())
    else {
        return;
    };
    apply_reduce_motion(&*appearance, cx);
}

#[cfg(test)]
#[path = "platform_tests.rs"]
mod tests;
