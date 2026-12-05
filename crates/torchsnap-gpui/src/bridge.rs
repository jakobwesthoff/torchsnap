// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where `torchsnap-core` calls into the GPUI launcher.
//!
//! The core calls `HostServices` and `ControlHost` synchronously from its
//! tokio threads, while all GPUI state lives on the main thread and is
//! `!Send`. Both are therefore proxies: each call that touches the window
//! becomes a [`UiCommand`] on a channel that a foreground task drains,
//! and calls that need an answer wait for it on a reply channel with a
//! timeout.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::App;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;
use torchsnap_core::app_dirs::AppDirs;
use torchsnap_core::control::handler::ControlError;
use torchsnap_core::control::host::{BuildInfo, ControlHost, HostInfo, StatusReport, WindowInfo};
use torchsnap_core::control::snapshot::LauncherSnapshot;
use torchsnap_core::host::{HostEvent, HostServices, ShortcutRegistration};

use crate::shell;

/// How long a core thread waits for the main thread to answer. The Tauri
/// build waits as long for its frontend's snapshot.
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

// =========================================================
// Commands for the main thread
// =========================================================

pub enum ControlRequest {
    Status,
    Show,
    Hide,
    Toggle,
    Dismiss,
    SetQuery(String),
    Snapshot,
}

pub enum ControlReply {
    Status(StatusReport),
    Done,
    Snapshot(LauncherSnapshot),
}

pub enum UiCommand {
    /// The launcher's global shortcut.
    Toggle,
    Quit,
    HotkeyPressed(u32),
    RegisterShortcuts(
        Vec<ShortcutRegistration>,
        std_mpsc::Sender<BTreeMap<String, String>>,
    ),
    Control(ControlRequest, std_mpsc::Sender<ControlReply>),
}

pub type UiSender = mpsc::UnboundedSender<UiCommand>;

/// Creates the channel and the foreground task that runs every command on
/// the main thread. Call once inside GPUI's `run` closure.
pub fn start(cx: &mut App) -> UiSender {
    let (sender, mut receiver) = mpsc::unbounded::<UiCommand>();

    // Global hotkey presses arrive on whatever thread global-hotkey uses;
    // they join the same queue.
    let hotkeys = sender.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            hotkeys
                .unbounded_send(UiCommand::HotkeyPressed(event.id))
                .ok();
        }
    }));

    cx.spawn(async move |cx| {
        while let Some(command) = receiver.next().await {
            cx.update(|cx| run_command(command, cx));
        }
    })
    .detach();
    sender
}

fn run_command(command: UiCommand, cx: &mut App) {
    match command {
        UiCommand::Toggle => shell::toggle(cx),
        UiCommand::Quit => shell::quit(cx),
        UiCommand::HotkeyPressed(id) => {
            let handler = HOTKEYS.with_borrow(|registry| registry.handler(id));
            if let Some(handler) = handler {
                handler();
            }
        }
        UiCommand::RegisterShortcuts(registrations, reply) => {
            let rejected = HOTKEYS.with_borrow_mut(|registry| registry.replace(registrations));
            reply.send(rejected).ok();
        }
        UiCommand::Control(request, reply) => {
            reply.send(shell::control(request, cx)).ok();
        }
    }
}

/// Sends `command` and waits for its answer, unless the main thread is
/// gone or too slow.
fn ask<T>(
    ui: &UiSender,
    command: impl FnOnce(std_mpsc::Sender<T>) -> UiCommand,
) -> Result<T, ControlError> {
    let (reply, answer) = std_mpsc::channel();
    ui.unbounded_send(command(reply))
        .map_err(|_| ControlError::Internal {
            message: "the launcher has shut down".into(),
        })?;
    answer
        .recv_timeout(REPLY_TIMEOUT)
        .map_err(|_| ControlError::Unanswered {
            message: "the launcher did not answer in time".into(),
        })
}

// =========================================================
// Global hotkeys
// =========================================================

/// The hotkeys the core asked for. Lives on the main thread: the
/// manager installs a Carbon event handler, which belongs there.
#[derive(Default)]
struct HotkeyRegistry {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    handlers: HashMap<u32, Arc<dyn Fn() + Send + Sync>>,
}

thread_local! {
    static HOTKEYS: RefCell<HotkeyRegistry> = RefCell::new(HotkeyRegistry::default());
}

impl HotkeyRegistry {
    fn handler(&self, id: u32) -> Option<Arc<dyn Fn() + Send + Sync>> {
        self.handlers.get(&id).cloned()
    }

    /// Replaces every registration, as the Tauri host does. Returns the
    /// settings keys whose shortcut the OS refused, with the reason.
    fn replace(&mut self, registrations: Vec<ShortcutRegistration>) -> BTreeMap<String, String> {
        let mut rejected = BTreeMap::new();
        let manager = match &self.manager {
            Some(manager) => manager,
            None => match GlobalHotKeyManager::new() {
                Ok(manager) => self.manager.insert(manager),
                Err(error) => {
                    for registration in registrations {
                        rejected.insert(registration.settings_key, error.to_string());
                    }
                    return rejected;
                }
            },
        };
        manager.unregister_all(&self.registered).ok();
        self.registered.clear();
        self.handlers.clear();
        for registration in registrations {
            match manager.register(registration.shortcut) {
                Ok(()) => {
                    self.registered.push(registration.shortcut);
                    self.handlers
                        .insert(registration.shortcut.id(), registration.on_press);
                }
                Err(error) => {
                    rejected.insert(registration.settings_key, error.to_string());
                }
            }
        }
        rejected
    }
}

// =========================================================
// HostServices
// =========================================================

pub struct GpuiHostServices {
    dirs: AppDirs,
    resource_dir: Option<PathBuf>,
    ui: UiSender,
}

impl GpuiHostServices {
    pub fn new(dirs: AppDirs, resource_dir: Option<PathBuf>, ui: UiSender) -> Self {
        Self {
            dirs,
            resource_dir,
            ui,
        }
    }
}

fn run_open(args: &[&str]) -> Result<(), String> {
    let status = Command::new("open")
        .args(args)
        .status()
        .map_err(|error| format!("could not start open: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("open exited with {status}"))
    }
}

impl HostServices for GpuiHostServices {
    fn home_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.home_dir.clone())
    }
    fn config_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.config_dir.clone())
    }
    fn data_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.data_dir.clone())
    }
    fn app_data_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.app_data_dir.clone())
    }
    fn app_cache_dir(&self) -> anyhow::Result<PathBuf> {
        Ok(self.dirs.app_cache_dir.clone())
    }
    fn resource_dir(&self) -> Option<PathBuf> {
        self.resource_dir.clone()
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        run_open(&[url])
    }
    fn open_path(&self, path: &str) -> Result<(), String> {
        run_open(&[path])
    }
    fn reveal_path(&self, path: &str) -> Result<(), String> {
        run_open(&["-R", path])
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        // SAFETY: `NSPasteboardTypeString` is an immutable AppKit constant.
        let string_type = unsafe { NSPasteboardTypeString };
        if pasteboard.setString_forType(&NSString::from_str(text), string_type) {
            Ok(())
        } else {
            Err("the pasteboard refused the text".into())
        }
    }

    fn quit(&self) {
        self.ui.unbounded_send(UiCommand::Quit).ok();
    }

    // The GPUI launcher has no settings, devtools or gadget view windows.
    fn show_settings(&self, gadget_id: Option<&str>) {
        eprintln!("torchsnap-gpui: settings window requested ({gadget_id:?}), not available");
    }
    fn show_devtools(&self) {
        eprintln!("torchsnap-gpui: developer tools requested, not available");
    }
    fn show_launcher_with_gadget_view(
        &self,
        gadget_id: &str,
        view: &str,
        _data: Option<serde_json::Value>,
    ) {
        eprintln!("torchsnap-gpui: gadget view {gadget_id}/{view} requested, not available");
    }

    fn on_launcher_shortcut(&self) {
        self.ui.unbounded_send(UiCommand::Toggle).ok();
    }

    fn register_shortcuts(
        &self,
        registrations: Vec<ShortcutRegistration>,
    ) -> BTreeMap<String, String> {
        if MainThreadMarker::new().is_some() {
            return HOTKEYS.with_borrow_mut(|registry| registry.replace(registrations));
        }
        let keys: Vec<String> = registrations
            .iter()
            .map(|registration| registration.settings_key.clone())
            .collect();
        ask(&self.ui, |reply| {
            UiCommand::RegisterShortcuts(registrations, reply)
        })
        .unwrap_or_else(|error| {
            keys.into_iter()
                .map(|key| (key, error.message().to_owned()))
                .collect()
        })
    }

    fn emit(&self, _event: HostEvent) {}
}

// =========================================================
// ControlHost
// =========================================================

pub struct GpuiControl {
    ui: UiSender,
    socket: PathBuf,
    data_dir: PathBuf,
}

impl GpuiControl {
    pub fn new(ui: UiSender, data_dir: PathBuf) -> Self {
        Self {
            ui,
            socket: data_dir.join("control.sock"),
            data_dir,
        }
    }

    fn request(&self, request: ControlRequest) -> Result<ControlReply, ControlError> {
        ask(&self.ui, |reply| UiCommand::Control(request, reply))
    }

    fn expect_done(&self, request: ControlRequest) -> Result<(), ControlError> {
        match self.request(request)? {
            ControlReply::Done => Ok(()),
            _ => Err(unexpected()),
        }
    }
}

fn unexpected() -> ControlError {
    ControlError::Internal {
        message: "the launcher answered a different request".into(),
    }
}

impl ControlHost for GpuiControl {
    fn socket_path(&self) -> PathBuf {
        self.socket.clone()
    }

    fn status(&self) -> Result<StatusReport, ControlError> {
        match self.request(ControlRequest::Status)? {
            ControlReply::Status(report) => Ok(report),
            _ => Err(unexpected()),
        }
    }

    fn show(&self) -> Result<(), ControlError> {
        self.expect_done(ControlRequest::Show)
    }

    fn hide(&self) -> Result<(), ControlError> {
        self.expect_done(ControlRequest::Hide)
    }

    fn toggle(&self) -> Result<(), ControlError> {
        self.expect_done(ControlRequest::Toggle)
    }

    fn dismiss(&self) -> Result<(), ControlError> {
        self.expect_done(ControlRequest::Dismiss)
    }

    fn set_query(&self, text: &str) -> Result<(), ControlError> {
        self.expect_done(ControlRequest::SetQuery(text.to_owned()))
    }

    fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
        match self.request(ControlRequest::Snapshot)? {
            ControlReply::Snapshot(snapshot) => Ok(snapshot),
            _ => Err(unexpected()),
        }
    }

    fn windows(&self) -> Vec<WindowInfo> {
        Vec::new()
    }

    fn info(&self) -> Result<HostInfo, ControlError> {
        Ok(HostInfo {
            build: BuildInfo {
                version: env!("CARGO_PKG_VERSION"),
                git_hash: "gpui",
            },
            data_dir: self.data_dir.clone(),
            tray_id: None,
            display: None,
        })
    }
}
