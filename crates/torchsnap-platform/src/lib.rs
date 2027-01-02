// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Operating system services for Torchsnap, each behind a trait with a
//! macOS implementation, a recording fake (`fake`) and an implementation
//! that refuses every call (`unsupported`). The Linux implementations in
//! `linux` cover a part of them. An implementation macOS and Linux share
//! lives in `unix`. Depends on neither GPUI nor a crate of
//! the core family (ADR 77).
//!
//! The services come in two bundles, by the thread they may run on:
//!
//! - [`Platform`] is `Send + Sync`: core threads, the blocking pool and
//!   the GPUI foreground may all call it.
//! - [`MainThreadPlatform`] holds the services whose objects AppKit ties to
//!   the main thread (windows, the Carbon hotkey handler, the status item,
//!   the key event monitor). It is `!Send`; the app keeps it on the GPUI
//!   foreground, which is the main thread.
//!
//! [`Features`] on [`Platform`] tells the UI which features exist, so it
//! leaves out the rows of the others.
//!
//! Events that start in the OS (a hotkey press, a tray click, a second
//! launch) leave through the sinks in [`PlatformSinks`], given once at
//! construction. A sink must be cheap and must not block: the app's sinks
//! post to its main-thread queue. The one exception is a change of a
//! system setting, which [`SystemAppearance::watch_reduce_motion`]
//! registers on the service itself.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod clipboard_backend;
#[cfg(test)]
mod error_summary;
pub mod fake;
pub mod geometry;
mod hotkey_ledger;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod mascot_store;
mod resource_name;
mod resources;
#[cfg(all(unix, any(test, target_os = "macos")))]
mod swap_probe;
#[cfg(unix)]
pub mod unix;
pub mod unsupported;
pub mod watched;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

pub use global_hotkey::hotkey::HotKey;
pub use raw_window_handle::RawWindowHandle;
pub use torchsnap_clipboard::{
    ClipContent, ClipFormat, ClipboardChange, ContentOrigin, ImageFormat, MAX_CHANGE_BYTES,
    OnChange, WatchHandle, WriteMarks,
};

pub use geometry::{Rect, Screen, screen_at};
pub use mascot_store::{MascotStore, MascotStoreError};
pub use resource_name::ResourceName;
pub use resources::{InstallLayout, ResourceLookup};

// =========================================================
// Errors
// =========================================================

/// The cause of a failed platform call: an `io::Error`, a library
/// error, an `anyhow::Error` with the context an implementation added,
/// or a message where the OS gave no error.
///
/// A `Cause` made from an `anyhow::Error` cannot be downcast, because
/// anyhow boxes its own wrapper.
pub type Cause = Box<dyn std::error::Error + Send + Sync + 'static>;

/// Why a platform call did not happen. `operation` names the trait method,
/// so a log line says what failed without a backtrace. The cause is the
/// error's source, so a log line that renders the chain carries it.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    /// This platform has no implementation of the call.
    #[error("{operation} is not supported on this platform")]
    Unsupported { operation: &'static str },
    /// A main-thread service was called from another thread.
    #[error("{operation} must run on the main thread")]
    NotMainThread { operation: &'static str },
    /// The OS refused or the call failed.
    #[error("{operation} failed")]
    Failed {
        operation: &'static str,
        #[source]
        source: Cause,
    },
    /// The user's account may not change the app's folder or the bundle,
    /// so the swap cannot replace the app. The installed app is untouched.
    #[error("{operation} may not change the app's folder")]
    NotWritable {
        operation: &'static str,
        #[source]
        source: Cause,
    },
    /// The volume of the app has no atomic swap (`RENAME_SWAP`), so the
    /// swap cannot replace the app. The installed app is untouched.
    #[error("{operation} cannot swap two folders on the app's volume")]
    CannotSwap {
        operation: &'static str,
        #[source]
        source: Cause,
    },
}

impl PlatformError {
    pub fn failed(operation: &'static str, source: impl Into<Cause>) -> Self {
        Self::Failed {
            operation,
            source: source.into(),
        }
    }

    /// The cause the OS reported, without the operation around it. An
    /// error with no cause of its own is its own cause.
    pub fn into_cause(self) -> Cause {
        match self {
            Self::Failed { source, .. }
            | Self::NotWritable { source, .. }
            | Self::CannotSwap { source, .. } => source,
            other => Box::new(other),
        }
    }
}

pub type PlatformResult<T> = Result<T, PlatformError>;

// =========================================================
// Send + Sync services
// =========================================================

/// How long an open waits for the system: until `deadline`, or until
/// `cancel` is set, whichever comes first. The default waits as long as
/// the open takes.
#[derive(Clone, Debug, Default)]
pub struct OpenLimit {
    pub deadline: Option<Instant>,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl OpenLimit {
    /// No limit: the open waits as long as the system takes.
    pub fn none() -> Self {
        Self::default()
    }
}

/// Hands a URL or file to the system: the default browser, the default
/// app for a file, Finder. Blocks while the system starts the handler, so
/// callers on the GPUI foreground go through the blocking pool. An open
/// that reaches its `limit` stops waiting and fails; what the system
/// already started may still happen.
pub trait Opener: Send + Sync {
    fn open_url(&self, url: &str, limit: &OpenLimit) -> PlatformResult<()>;
    fn open_path(&self, path: &Path, limit: &OpenLimit) -> PlatformResult<()>;
    fn reveal_path(&self, path: &Path, limit: &OpenLimit) -> PlatformResult<()>;
}

/// The system clipboard. Any app may change it, Torchsnap's own text
/// fields included, which copy through GPUI.
pub trait Clipboard: Send + Sync {
    /// Calls `on_change` for every change after this call, on a thread of
    /// its own, until the handle is dropped. [`WatchHandle`] says where it
    /// must not be dropped.
    fn watch(&self, on_change: OnChange) -> PlatformResult<WatchHandle>;

    /// Puts `contents` on the clipboard as one copy, with `marks` beside
    /// them.
    fn write(&self, contents: Vec<ClipContent>, marks: &WriteMarks) -> PlatformResult<()>;

    /// Hands what Torchsnap wrote to the system's clipboard manager, within
    /// `limit`, for the quit. Does nothing where Torchsnap has nothing to
    /// hand over.
    fn hand_off(&self, _limit: Duration) {}
}

/// Where a downloaded file came from, as the system recorded it when the
/// file was downloaded. Each part is optional, as browsers record what
/// they know.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadOrigin {
    pub download_url: Option<String>,
    /// The page the download started from.
    pub referrer_url: Option<String>,
    /// The app that downloaded the file, such as `Safari`.
    pub downloaded_by: Option<String>,
}

/// What the system recorded about downloaded files.
pub trait Downloads: Send + Sync {
    /// Where `file` was downloaded from. `None` for a file the system
    /// recorded nothing about, such as one made locally or copied without
    /// its metadata.
    fn origin(&self, file: &Path) -> PlatformResult<Option<DownloadOrigin>>;
}

/// Where an installed application lives.
pub trait ApplicationLookup: Send + Sync {
    /// The path of the application `identifier` names, or `None` when
    /// none is installed under it. On macOS it is a bundle identifier such
    /// as `com.apple.Safari`, found wherever the user has moved or
    /// reinstalled the application. On Linux it is a desktop file ID such
    /// as `org.gnome.Nautilus.desktop`, and the path is that of the
    /// `.desktop` file.
    ///
    /// The identifier may come from a gadget, so an implementation must
    /// not read it as a path.
    fn path_for_identifier(&self, identifier: &str) -> PlatformResult<Option<PathBuf>>;
}

/// Launch at login, compatible with the LaunchAgent that releases up to 0.16
/// wrote (`~/Library/LaunchAgents/Torchsnap.plist`).
pub trait LoginItem: Send + Sync {
    fn is_enabled(&self) -> PlatformResult<bool>;
    fn set_enabled(&self, enabled: bool) -> PlatformResult<()>;
}

/// System settings the theme and the components follow, other than the
/// light or dark appearance, which GPUI reports per window.
///
/// A change of a setting does not leave through [`PlatformSinks`]: the
/// service owns a registration the caller can replace, which is how the
/// fake drives it in tests.
pub trait SystemAppearance: Send + Sync {
    /// "Reduce motion" in the accessibility settings.
    fn reduce_motion(&self) -> bool;

    /// Calls `on_change` each time the Reduce motion setting changes, from
    /// whichever thread the system uses. The callback carries no value:
    /// the receiver reads [`SystemAppearance::reduce_motion`] itself, when
    /// it runs. Replaces the callback an earlier call registered. Like a
    /// sink, the callback must be cheap and must not block.
    fn watch_reduce_motion(&self, on_change: Arc<dyn Fn() + Send + Sync>);
}

/// Files the app ships next to its binary.
pub trait Resources: Send + Sync {
    /// The directory `TORCHSNAP_RESOURCE_DIR` names, or the resource
    /// directory of the install the binary sits in (`Contents/Resources`
    /// of the bundle on macOS, `share/torchsnap` next to `bin` on Linux).
    /// `None` when neither exists.
    fn resource_dir(&self) -> Option<PathBuf>;

    /// Where `name` lives: below [`Resources::resource_dir`], and in debug
    /// builds in the checkout as the last choice. `None` when it exists
    /// nowhere.
    fn resolve(&self, name: ResourceName) -> Option<PathBuf> {
        let path = self.resource_dir()?.join(name.bundle_path());
        path.exists().then_some(path)
    }
}

/// A later launch of the app while one runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardedLaunch {
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

/// What this process is after claiming the single-instance endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceRole {
    /// The first instance: later launches arrive through
    /// [`PlatformSinks::on_launch`].
    Primary,
    /// Another instance runs; forward this launch and exit.
    Secondary,
}

/// One running Torchsnap per user. Runs before GPUI starts, so it needs
/// no main-thread service.
pub trait SingleInstance: Send + Sync {
    fn acquire(&self) -> PlatformResult<InstanceRole>;
    fn forward(&self, launch: &ForwardedLaunch) -> PlatformResult<()>;
    /// Gives the endpoint up at quit: stops serving it, removes it and
    /// lets the next start become the primary at once. Does nothing for a
    /// secondary or a second call.
    fn release(&self) -> PlatformResult<()>;
}

/// Which code signatures [`BundleInstaller`] accepts on a staged bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignaturePolicy {
    /// A valid signature that satisfies the running app's designated
    /// requirement: same identifier, same signing team. An ad-hoc signed
    /// update never passes, since an ad-hoc requirement names one exact
    /// build.
    MatchRunningApp,
    /// Any valid signature, ad hoc included. Only for the local update
    /// rehearsal, whose builds are signed ad hoc.
    AnyValid,
}

/// Swaps an installed bundle for a staged one and relaunches it. The rules
/// that decide whether an install is allowed live in core; this trait only
/// checks signatures, moves files and starts processes. Core's
/// `BundleSwap` has the same operations; the app maps one onto the other.
/// Every call blocks, so callers run it off the main thread.
pub trait BundleInstaller: Send + Sync {
    /// The bundle the running binary belongs to. Core's `location.rs`
    /// decides whether it can replace itself there.
    fn locate(&self) -> PlatformResult<PathBuf>;
    /// A directory on `bundle`'s volume for the staging directory, as the
    /// swap is a rename and works only within one volume.
    fn staging_root(&self, bundle: &Path) -> PlatformResult<PathBuf>;
    /// Whether the volume that holds `bundle` is mounted read-only. Core's
    /// `location.rs` refuses an update for a bundle on a read-only volume
    /// under `/Volumes`.
    fn volume_is_read_only(&self, bundle: &Path) -> PlatformResult<bool>;
    /// Whether the volume that holds `bundle` is a mounted disk image.
    /// Core asks only for a bundle on a read-only volume, to word the
    /// refusal. A network share is none.
    fn volume_is_disk_image(&self, bundle: &Path) -> PlatformResult<bool>;
    /// Checks the code signature of the staged bundle under `policy`.
    fn verify_staged(&self, staged: &Path, policy: SignaturePolicy) -> PlatformResult<()>;
    /// Whether the user may change the folder that holds `bundle` and
    /// `bundle` itself, which the swap needs. Core asks before the
    /// download starts.
    fn bundle_is_writable(&self, bundle: &Path) -> PlatformResult<bool>;
    /// Whether the volume that holds `bundle` can exchange two paths in one
    /// step, which the swap needs. Core asks before the download starts.
    fn volume_can_swap(&self, bundle: &Path) -> PlatformResult<bool>;
    /// Replaces `bundle` with `staged` by one atomic swap, which leaves
    /// the previous app at `staged`. A swap the user may not make is
    /// [`PlatformError::NotWritable`], one the volume cannot make
    /// [`PlatformError::CannotSwap`]; both leave `bundle` as it was, as
    /// does any other failure. `thread` is the console thread of the update
    /// (`update:<version>`), which the swap's records carry.
    fn install(&self, staged: &Path, bundle: &Path, thread: &str) -> PlatformResult<()>;
    /// Starts `bundle` once this process has exited.
    fn relaunch(&self, bundle: &Path) -> PlatformResult<()>;
}

/// An installed application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredApp {
    /// What identifies the app across scans, for the launcher's history.
    /// macOS: the bundle path. Linux: the desktop file ID,
    /// such as `org.gnome.Nautilus.desktop`.
    pub id: String,
    /// The name to show, in the system language.
    pub name: String,
    /// The bundle on macOS, the `.desktop` file on Linux.
    pub path: PathBuf,
    /// Further texts a search finds the app by, besides its name. Each is
    /// any string, a phrase with spaces as well as a single word; the
    /// search matches against them as written and never shows them.
    pub keywords: Vec<String>,
}

pub trait AppDiscovery: Send + Sync {
    /// The installed applications a user can launch. An app the user starts
    /// on purpose is included even when it shows no window of its own, such
    /// as a menu-bar app. A part of another application that the user does
    /// not start, such as a login item or a helper process, is left out.
    ///
    /// The launcher replaces its list and deletes the icons of apps no
    /// longer listed on `Ok`, and keeps both on `Err`. An implementation
    /// whose backend can answer with nothing when it fails returns `Err` for
    /// a list without any app.
    fn applications(&self) -> PlatformResult<Vec<DiscoveredApp>>;
}

/// Starts applications the way the desktop does. Launching is not
/// [`Opener::open_path`]: on Linux, opening a `.desktop` file shows it in
/// the text editor.
pub trait AppLauncher: Send + Sync {
    /// Starts the application at `app`, the [`DiscoveredApp::path`]: a
    /// bundle on macOS, a `.desktop` file on Linux. Returns once the system
    /// took it on, or fails at `limit`.
    fn launch(&self, app: &Path, limit: &OpenLimit) -> PlatformResult<()>;
}

/// A pane of the system settings app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsPane {
    /// The pane's own identifier. macOS: the `CFBundleIdentifier` of its
    /// extension. Linux: the desktop file ID, such as
    /// `gnome-display-panel.desktop`.
    pub id: String,
    /// The display name in the user's language.
    pub name: String,
    /// As [`DiscoveredApp::keywords`].
    pub keywords: Vec<String>,
    /// The file [`Icons::file_icon`] draws the pane's icon from: the
    /// `.appex` bundle on macOS, the `.desktop` file on Linux. Linux also
    /// opens the pane by starting this file.
    pub icon_source: PathBuf,
}

/// The panes of the system settings app.
pub trait SystemSettings: Send + Sync {
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>>;

    /// Shows `pane`, one that `panes()` listed, in the system settings.
    /// Returns once the system took it on, or fails at `limit`. macOS
    /// opens `x-apple.systempreferences:<id>`; Linux starts the pane's
    /// `.desktop` file through [`AppLauncher`].
    fn open(&self, pane: &SettingsPane, limit: &OpenLimit) -> PlatformResult<()>;
}

/// An icon as [`Icons`] hands it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconImage {
    /// A picture in its own colours, as PNG.
    Png(Vec<u8>),
    /// A one-colour SVG file that the UI fills with its text colour, such
    /// as a freedesktop `-symbolic` icon. It is drawn by the UI, never
    /// into a picture.
    TemplateIcon(PathBuf),
}

/// File and app icons as the system draws them.
pub trait Icons: Send + Sync {
    /// The icon for `path`, `size` pixels square where it is a picture.
    /// macOS: the icon Finder shows, as PNG. Linux: for a `.desktop` file,
    /// the icon its `Icon=` key names in the current icon theme.
    fn file_icon(&self, path: &Path, size: u32) -> PlatformResult<IconImage>;

    /// The name of the icon theme [`Icons::file_icon`] draws from now.
    /// `None` where icons have no theme (macOS).
    fn icon_theme(&self) -> Option<String> {
        None
    }
}

/// Facts about the running system.
pub trait SystemInfo: Send + Sync {
    /// BCP 47 tag of the user's preferred locale.
    fn locale(&self) -> Option<String>;
    /// The OS version as (major, minor, patch), such as `(15, 4, 1)`.
    fn os_version(&self) -> PlatformResult<(u32, u32, u32)>;
}

/// The user's session on this computer. Each call returns once the system
/// took the request on and blocks until then, so callers run it off the
/// main thread. [`Features`] has a flag for each call, which says whether
/// it exists.
pub trait UserSession: Send + Sync {
    fn lock_screen(&self) -> PlatformResult<()>;
    fn sleep(&self) -> PlatformResult<()>;
    fn restart(&self) -> PlatformResult<()>;
    fn shut_down(&self) -> PlatformResult<()>;
    fn log_out(&self) -> PlatformResult<()>;
}

/// The system-wide dark mode that apps follow. Torchsnap's own windows
/// read their appearance from GPUI, per window; this service changes the
/// setting. Each call blocks, so callers run it off the main thread.
/// [`Features::dark_mode`] says whether it exists.
pub trait DarkMode: Send + Sync {
    fn is_enabled(&self) -> PlatformResult<bool>;
    fn set_enabled(&self, enabled: bool) -> PlatformResult<()>;
}

/// The trash of the user's files. [`Features::trash`] says whether it
/// exists.
pub trait Trash: Send + Sync {
    /// Deletes every item in the trash for good. Blocks until the system
    /// took the request on.
    fn empty(&self) -> PlatformResult<()>;
}

/// The screen saver. [`Features::screen_saver`] says whether it exists.
pub trait ScreenSaver: Send + Sync {
    /// Starts the screen saver now. Blocks until the system took the
    /// request on.
    fn start(&self) -> PlatformResult<()>;
}

/// The optical disc drive. [`Features::disc_drive`] says whether the
/// system can drive one, not whether a drive or a disc is there.
pub trait DiscDrive: Send + Sync {
    /// Ejects the disc, or opens an empty tray. Blocks until the drive
    /// answered.
    fn eject(&self) -> PlatformResult<()>;
}

// =========================================================
// Main-thread services
// =========================================================

/// The raw handle of `window`, which the window calls take. `None` for a
/// window that has none.
pub fn raw_handle_of(window: &dyn raw_window_handle::HasWindowHandle) -> Option<RawWindowHandle> {
    window.window_handle().ok().map(|handle| handle.as_raw())
}

/// The displays and the pointer, in global coordinates.
pub trait Screens {
    /// Every screen, the primary one first.
    fn screens(&self) -> Vec<Screen>;
    /// The mouse position in global coordinates.
    fn cursor(&self) -> (f64, f64);
    /// The screen the mouse is on. `None` when the position is outside
    /// every screen.
    fn cursor_display(&self) -> Option<Screen> {
        let (x, y) = self.cursor();
        screen_at(&self.screens(), x, y)
    }
    /// The screen the mouse is on, or the primary one when the mouse is on
    /// none. `None` without screens.
    fn cursor_display_or_primary(&self) -> Option<Screen> {
        self.cursor_display()
            .or_else(|| self.screens().first().copied())
    }
    /// The primary screen's backing scale factor.
    fn main_screen_scale(&self) -> f64;
}

/// How the launcher window must be opened. GPUI-free: the app translates
/// it into window options.
#[derive(Clone, Debug, PartialEq)]
pub enum OverlayCreation {
    /// A pop-up that opens hidden and unfocused; the platform places and
    /// shows it (macOS).
    Popup,
    /// A dialog that opens shown and focused, without a frame from the window
    /// manager (Linux). The compositor places it on Wayland; on X11 the
    /// platform moves it.
    Dialog,
}

/// What became of a frame the overlay was given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placed {
    /// The platform moved and sized the window.
    Done,
    /// The app sizes the window through GPUI. The platform has moved it
    /// (X11), or the compositor places it (Wayland).
    ResizeTo { width: f64, height: f64 },
}

/// The launcher window. Chosen once by the platform; the app calls it at
/// fixed points of opening and showing the launcher. The window is named
/// by its raw handle, so this crate needs no GPUI type.
pub trait OverlayWindow {
    /// How to open the window.
    fn creation(&self) -> OverlayCreation;
    /// The area the launcher places its card in. `display` is the bounds
    /// of the display GPUI reports for the window, when it knows one.
    fn work_area(&self, display: Option<Rect>) -> Option<Rect>;
    /// Called before the first frame.
    fn prepare(&self, window: RawWindowHandle) -> PlatformResult<()>;
    /// Puts the window at `frame`, or says that the app must size it.
    fn place(&self, window: RawWindowHandle, frame: Rect) -> PlatformResult<Placed>;
    /// Brings the placed window to the screen.
    fn show(&self, window: RawWindowHandle) -> PlatformResult<()>;
    /// How long after a focus loss hid the launcher a toggle still counts
    /// as the key press that took the focus, and leaves the launcher
    /// hidden. Where a desktop's own shortcut runs the toggle, its key
    /// press can take the focus from the open launcher, which hides it,
    /// before the toggle reaches the app; the toggle would show it again.
    /// Zero where a shortcut takes no focus.
    fn focus_loss_toggle_grace(&self) -> Duration {
        Duration::ZERO
    }
    /// The raw handle of `window`, which the calls above take. `None` for
    /// a window that has none. The recording fake gives every window a
    /// handle, as GPUI's test windows have none.
    fn handle_of(
        &self,
        window: &dyn raw_window_handle::HasWindowHandle,
    ) -> Option<RawWindowHandle> {
        raw_handle_of(window)
    }
}

/// Calls on a titled auxiliary window (Settings, Welcome, the console)
/// that GPUI has no API for. The window is named by its raw handle, so
/// this crate needs no GPUI type.
pub trait AuxiliaryWindow {
    /// Lets the window follow the user between Spaces and go full screen
    /// with its own Space, as auxiliary windows do.
    fn set_collection_behavior(&self, window: RawWindowHandle) -> PlatformResult<()>;
    /// Enables or disables the title bar's close button, for a window
    /// that is not allowed to close right now.
    fn set_close_enabled(&self, window: RawWindowHandle, enabled: bool) -> PlatformResult<()>;
    /// The raw handle of `window`, which the calls above take. `None` for
    /// a window that has none. The recording fake gives every window a
    /// handle, as GPUI's test windows have none.
    fn handle_of(
        &self,
        window: &dyn raw_window_handle::HasWindowHandle,
    ) -> Option<RawWindowHandle> {
        raw_handle_of(window)
    }
}

/// The app's active state and how it shows itself to the system.
pub trait AppActivation {
    /// Gives up the app's active state, so keyboard input goes back to the
    /// app that was active before. A no-op where the platform needs none.
    fn deactivate_app(&self) {}
    /// Switches the app between the Regular activation policy (Dock icon,
    /// Cmd+Tab entry) and Accessory (neither). Window managers such as
    /// yabai attach to an app through the Accessibility API only when they
    /// see it as Regular, so an app that starts as Accessory gets a short
    /// Regular phase and goes back. A no-op where the platform has no such
    /// managers.
    fn set_regular_activation(&self, _regular: bool) {}
    /// Whether the app is the active one, which owns the keyboard focus.
    /// `false` where the platform has no such state.
    fn app_is_active(&self) -> bool {
        false
    }
}

/// Which registered hotkey was pressed: [`HotKey::id`] of its accelerator.
pub type HotkeyId = u32;

/// A global shortcut to register. `key` names it for the caller, such as
/// the settings key the accelerator came from.
#[derive(Debug, Clone, PartialEq)]
pub struct HotkeyBinding {
    pub key: String,
    pub accelerator: HotKey,
}

/// Global shortcuts. Presses leave through [`PlatformSinks::on_hotkey`].
pub trait Hotkeys {
    /// Replaces every registration. Returns the keys the OS refused, with
    /// the reason. A refused key stays in the set, so the next
    /// [`Hotkeys::resume`] tries it again. While paused the OS is not
    /// asked: the set registers on `resume`, which reports the refusals,
    /// and a key refused before keeps its refusal until then.
    fn replace(&self, bindings: Vec<HotkeyBinding>) -> BTreeMap<String, PlatformError>;
    /// Unregisters everything until [`Hotkeys::resume`], so the shortcut
    /// recorder can capture a combination that is registered. Every key
    /// is tried. When the OS cannot unregister one, that shortcut stays
    /// registered and may fire during the recording, and the error says
    /// so; `resume` registers it again and the OS decides whether that
    /// works.
    fn pause(&self) -> PlatformResult<()>;
    /// Registers the set again, one key at a time. A refused key stays in
    /// the set, so the next `resume` tries it again.
    fn resume(&self) -> PlatformResult<Resumed>;
}

/// What [`Hotkeys::resume`] found when it registered the set again.
#[derive(Debug, Default)]
pub struct Resumed {
    /// The keys the OS refused, with the reason.
    pub refused: BTreeMap<String, PlatformError>,
    /// Keys an earlier registration refused and this one registered, so a
    /// refusal shown for them is stale.
    pub recovered: Vec<String>,
}

/// One entry of the tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayMenuItem {
    /// `accelerator` is a key equivalent such as `CmdOrCtrl+Q`, drawn in
    /// the menu and active while the menu is open.
    Item {
        id: String,
        label: String,
        accelerator: Option<String>,
    },
    Separator,
}

/// What the user did with the tray icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    LeftClick,
    MenuItem { id: String },
}

/// The status item. Events leave through [`PlatformSinks::on_tray`].
pub trait Tray {
    /// Shows the icon (a template PNG) with `menu`, replacing any earlier
    /// icon and menu.
    fn show(&self, icon_png: &[u8], menu: Vec<TrayMenuItem>) -> PlatformResult<()>;
    fn set_label(&self, id: &str, label: &str) -> PlatformResult<()>;
    fn set_visible(&self, id: &str, visible: bool) -> PlatformResult<()>;
    /// The status item's id as the OS-side library names it, which the
    /// control channel reports. `None` before `show` and when it failed.
    fn id(&self) -> Option<String>;
}

/// How severe an [`Alert`] is, which decides the icon the system draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertLevel {
    Warning,
    Error,
}

/// A message the user has to acknowledge before anything else happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub level: AlertLevel,
    pub title: String,
    pub message: String,
    /// The label of the one button.
    pub button: String,
}

/// A system alert. For a failure that leaves nowhere else to say so,
/// such as an app that cannot start.
pub trait Alerts {
    /// Shows `alert` and returns once the user pressed its button. Blocks
    /// while the alert is open and runs a nested event loop, so it must
    /// not be called while the caller holds a borrow that other event
    /// handlers need.
    fn show(&self, alert: &Alert) -> PlatformResult<()>;
}

/// The physical key of a key event, which GPUI's `Keystroke` lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCode(pub u16);

/// Watches key events while the shortcut recorder records.
pub trait KeyCapture {
    fn begin(&self) -> PlatformResult<()>;
    fn end(&self);
    /// The key code of the key event being dispatched while a recording is
    /// active. Valid only inside a key callback.
    fn current_key(&self) -> Option<KeyCode>;
    /// The accelerator name of `code`, in the vocabulary of
    /// `HotKey::from_str` with the `Key` and `Digit` prefixes dropped (`A`,
    /// `1`). `None` for a modifier and for a key no global shortcut can
    /// register.
    fn key_name(&self, code: KeyCode) -> Option<&'static str>;
}

// =========================================================
// Bundles
// =========================================================

/// Where events that start in the OS go. Given once at construction,
/// since the OS-side handlers are process-wide and installed once.
#[derive(Clone)]
pub struct PlatformSinks {
    pub on_hotkey: Arc<dyn Fn(HotkeyId) + Send + Sync>,
    pub on_tray: Arc<dyn Fn(TrayEvent) + Send + Sync>,
    pub on_launch: Arc<dyn Fn(ForwardedLaunch) + Send + Sync>,
}

impl PlatformSinks {
    /// Sinks that drop every event, for tests and tools.
    pub fn discard() -> Self {
        Self {
            on_hotkey: Arc::new(|_| {}),
            on_tray: Arc::new(|_| {}),
            on_launch: Arc::new(|_| {}),
        }
    }
}

/// What this platform offers that the UI shows only where it exists. A
/// service of a missing feature answers [`PlatformError::Unsupported`]
/// when called; this tells the UI before that, so it leaves the row out
/// instead of showing an error. A field exists only where a row, a start
/// step or a launcher entry reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Features {
    /// A Dock icon the app can show or hide ("Show in Dock").
    pub dock: bool,
    /// Launch at login through [`LoginItem`].
    pub login_item: bool,
    /// Global shortcuts the app registers itself through [`Hotkeys`] and
    /// records through [`KeyCapture`].
    pub global_shortcut: bool,
    /// Locking the screen through [`UserSession::lock_screen`].
    pub lock_screen: bool,
    /// Putting the computer to sleep through [`UserSession::sleep`].
    pub sleep: bool,
    /// Restarting the computer through [`UserSession::restart`].
    pub restart: bool,
    /// Shutting the computer down through [`UserSession::shut_down`].
    pub shut_down: bool,
    /// Logging the user out through [`UserSession::log_out`].
    pub log_out: bool,
    /// Switching the system's dark mode through [`DarkMode`].
    pub dark_mode: bool,
    /// Emptying the trash through [`Trash`].
    pub trash: bool,
    /// Starting the screen saver through [`ScreenSaver`].
    pub screen_saver: bool,
    /// Ejecting a disc through [`DiscDrive`].
    pub disc_drive: bool,
}

impl Features {
    pub const ALL: Self = Self {
        dock: true,
        login_item: true,
        global_shortcut: true,
        lock_screen: true,
        sleep: true,
        restart: true,
        shut_down: true,
        log_out: true,
        dark_mode: true,
        trash: true,
        screen_saver: true,
        disc_drive: true,
    };

    pub const NONE: Self = Self {
        dock: false,
        login_item: false,
        global_shortcut: false,
        lock_screen: false,
        sleep: false,
        restart: false,
        shut_down: false,
        log_out: false,
        dark_mode: false,
        trash: false,
        screen_saver: false,
        disc_drive: false,
    };
}

/// The `Send + Sync` services.
#[derive(Clone)]
pub struct Platform {
    pub features: Features,
    pub opener: Arc<dyn Opener>,
    pub clipboard: Arc<dyn Clipboard>,
    pub downloads: Arc<dyn Downloads>,
    pub login_item: Arc<dyn LoginItem>,
    pub appearance: Arc<dyn SystemAppearance>,
    pub resources: Arc<dyn Resources>,
    pub single_instance: Arc<dyn SingleInstance>,
    pub bundle: Arc<dyn BundleInstaller>,
    pub app_discovery: Arc<dyn AppDiscovery>,
    pub app_launcher: Arc<dyn AppLauncher>,
    pub system_settings: Arc<dyn SystemSettings>,
    pub icons: Arc<dyn Icons>,
    pub applications: Arc<dyn ApplicationLookup>,
    pub system: Arc<dyn SystemInfo>,
    pub session: Arc<dyn UserSession>,
    pub dark_mode: Arc<dyn DarkMode>,
    pub trash: Arc<dyn Trash>,
    pub screen_saver: Arc<dyn ScreenSaver>,
    pub disc_drive: Arc<dyn DiscDrive>,
}

/// The services that live on the main thread.
#[derive(Clone)]
pub struct MainThreadPlatform {
    pub screens: Rc<dyn Screens>,
    pub overlay: Rc<dyn OverlayWindow>,
    pub activation: Rc<dyn AppActivation>,
    pub auxiliary_window: Rc<dyn AuxiliaryWindow>,
    pub hotkeys: Rc<dyn Hotkeys>,
    pub tray: Rc<dyn Tray>,
    pub key_capture: Rc<dyn KeyCapture>,
    pub alerts: Rc<dyn Alerts>,
}

impl Platform {
    /// Every service refuses with [`PlatformError::Unsupported`], and no
    /// feature exists.
    pub fn unsupported() -> Self {
        let unsupported = Arc::new(unsupported::Unsupported);
        Self {
            features: Features::NONE,
            opener: unsupported.clone(),
            clipboard: unsupported.clone(),
            downloads: unsupported.clone(),
            login_item: unsupported.clone(),
            appearance: unsupported.clone(),
            resources: unsupported.clone(),
            single_instance: unsupported.clone(),
            bundle: unsupported.clone(),
            app_discovery: unsupported.clone(),
            app_launcher: unsupported.clone(),
            system_settings: unsupported.clone(),
            icons: unsupported.clone(),
            applications: unsupported.clone(),
            system: unsupported.clone(),
            session: unsupported.clone(),
            dark_mode: unsupported.clone(),
            trash: unsupported.clone(),
            screen_saver: unsupported.clone(),
            disc_drive: unsupported,
        }
    }
}

thread_local! {
    /// The main-thread services of the thread that installed them. Only
    /// the main thread installs any, so other threads see `None`.
    static MAIN_THREAD_PLATFORM: RefCell<Option<MainThreadPlatform>> = const { RefCell::new(None) };
}

impl MainThreadPlatform {
    /// Makes these services the calling thread's, for code that runs on
    /// the main thread without a handle to them: a host callback core makes
    /// synchronously during start. Replaces an earlier installation.
    pub fn install(self) {
        MAIN_THREAD_PLATFORM.with_borrow_mut(|slot| *slot = Some(self));
    }

    /// The services the calling thread installed, if any.
    pub fn current() -> Option<Self> {
        MAIN_THREAD_PLATFORM.with_borrow(Clone::clone)
    }

    /// Every service refuses with [`PlatformError::Unsupported`].
    pub fn unsupported() -> Self {
        let unsupported = Rc::new(unsupported::Unsupported);
        Self {
            screens: unsupported.clone(),
            overlay: unsupported.clone(),
            activation: unsupported.clone(),
            auxiliary_window: unsupported.clone(),
            hotkeys: unsupported.clone(),
            tray: unsupported.clone(),
            key_capture: unsupported.clone(),
            alerts: unsupported,
        }
    }
}

#[cfg(test)]
mod tests;
