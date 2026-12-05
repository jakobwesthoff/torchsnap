// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Operating system services for Torchsnap, each behind a trait with a
//! macOS implementation, a recording fake (`fake`) and an implementation
//! that refuses every call (`unsupported`). Depends on neither GPUI nor
//! `torchsnap-core` (ADR 0073).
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
//! Events that start in the OS (a hotkey press, a tray click, a second
//! launch) leave through the sinks in [`PlatformSinks`], given once at
//! construction. A sink must be cheap and must not block: the app's sinks
//! post to its main-thread queue. The one exception is a change of a
//! system setting, which [`SystemAppearance::watch_reduce_motion`]
//! registers on the service itself.

#[cfg(test)]
mod error_summary;
pub mod fake;
pub mod geometry;
#[cfg(any(test, target_os = "macos"))]
mod hotkey_ledger;
#[cfg(all(test, target_os = "macos"))]
mod log_capture;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod mascot_store;
mod resource_name;
pub mod unsupported;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

pub use global_hotkey::hotkey::HotKey;
pub use raw_window_handle::RawWindowHandle;

pub use geometry::{Rect, Screen, screen_at};
pub use mascot_store::{MascotStore, MascotStoreError};
pub use resource_name::{REQUIRED_RESOURCES, ResourceName};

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
    /// The user cancelled a prompt the call needed, such as the
    /// administrator password prompt of an install.
    #[error("{operation} was cancelled")]
    Cancelled { operation: &'static str },
    /// The installed bundle was not replaced. `kept_backup` is set when
    /// the previous version did not return to its place and says where
    /// it is instead.
    #[error("{operation} failed{}", kept_note(.kept_backup.as_deref()))]
    NotReplaced {
        operation: &'static str,
        #[source]
        source: Cause,
        kept_backup: Option<PathBuf>,
    },
}

/// Where the previous version went, so a log line says where to find it.
fn kept_note(kept_backup: Option<&Path>) -> String {
    kept_backup
        .map(|backup| format!(", the previous version is kept at {}", backup.display()))
        .unwrap_or_default()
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
            Self::Failed { source, .. } | Self::NotReplaced { source, .. } => source,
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

/// The general pasteboard, write side only.
pub trait Clipboard: Send + Sync {
    fn write_text(&self, text: &str) -> PlatformResult<()>;
}

/// Launch at login, compatible with the LaunchAgent the Tauri build's
/// autostart plugin wrote (`~/Library/LaunchAgents/Torchsnap.plist`).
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
    /// `Contents/Resources` of the bundle, or the directory
    /// `TORCHSNAP_RESOURCE_DIR` names. `None` when neither exists.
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

/// Where the directory of a socket lies, which decides how strictly the
/// directory is checked before the socket is bound in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketHome {
    /// The app's data directory: the user's own, possibly a link to
    /// another volume, so it is not held to the private rules.
    DataDir,
    /// A short directory in the user's own temporary directory.
    UserTemp,
    /// A short directory in the shared `/tmp`, whose names anyone can
    /// predict.
    SharedTmp,
}

/// A socket path together with the kind of directory it lies in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketLocation {
    pub path: PathBuf,
    pub home: SocketHome,
}

/// One running Torchsnap per user. Runs before GPUI starts, so it needs
/// no main-thread service.
pub trait SingleInstance: Send + Sync {
    fn acquire(&self) -> PlatformResult<InstanceRole>;
    fn forward(&self, launch: &ForwardedLaunch) -> PlatformResult<()>;
    /// Gives the endpoint up at quit: stops serving it and removes it, so
    /// the next start does not have to probe a stale one. Does nothing
    /// for a secondary or a second call.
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
    /// Replaces `bundle` with `staged`, asking for administrator rights
    /// when the user cannot write `bundle`'s parent. The privileged install
    /// checks its own copy of `staged` under `policy` again and requires
    /// its `CFBundleShortVersionString` to be `version`. A cancelled
    /// prompt is [`PlatformError::Cancelled`]; any other failure is
    /// [`PlatformError::NotReplaced`], naming the previous version's place
    /// when it did not return to `bundle`.
    fn install(
        &self,
        staged: &Path,
        bundle: &Path,
        version: &str,
        policy: SignaturePolicy,
    ) -> PlatformResult<()>;
    /// Starts `bundle` once this process has exited.
    fn relaunch(&self, bundle: &Path) -> PlatformResult<()>;
}

/// An installed application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub name: String,
    pub path: PathBuf,
    pub bundle_id: Option<String>,
}

pub trait AppDiscovery: Send + Sync {
    fn applications(&self) -> PlatformResult<Vec<DiscoveredApp>>;
}

/// A pane of the system settings app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsPane {
    /// The pane's own identifier, the `CFBundleIdentifier` of its
    /// extension on macOS.
    pub id: String,
    /// The display name in the user's language.
    pub name: String,
    /// What `Opener::open_url` opens to show the pane.
    pub url: String,
    /// The bundle the pane's icon is drawn from, which `Icons` renders.
    pub bundle: PathBuf,
}

pub trait SettingsDiscovery: Send + Sync {
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>>;
}

/// File and app icons as the system draws them.
pub trait Icons: Send + Sync {
    /// The icon Finder shows for `path`, as PNG of `size` points square.
    fn file_icon_png(&self, path: &Path, size: u32) -> PlatformResult<Vec<u8>>;
}

/// Facts about the running system.
pub trait SystemInfo: Send + Sync {
    /// BCP 47 tag of the user's preferred locale.
    fn locale(&self) -> Option<String>;
    /// The OS version as (major, minor, patch), such as `(15, 4, 1)`.
    fn os_version(&self) -> PlatformResult<(u32, u32, u32)>;
}

// =========================================================
// Main-thread services
// =========================================================

/// AppKit calls on a window that GPUI has no API for. The window is named
/// by its raw handle, so this crate needs no GPUI type.
pub trait NativeWindow {
    /// Makes a borderless pop-up: no shadow, stays on deactivation, no
    /// traffic lights.
    fn prepare_panel(&self, window: RawWindowHandle) -> PlatformResult<()>;
    /// Moves and sizes the window in global coordinates (points, origin
    /// bottom left of the primary screen).
    fn set_frame(&self, window: RawWindowHandle, frame: Rect) -> PlatformResult<()>;
    /// Orders the window front and makes it key without activating the
    /// app, as the launcher needs.
    fn show_without_activation(&self, window: RawWindowHandle) -> PlatformResult<()>;
    /// Lets the window follow the user between Spaces and go full screen
    /// with its own Space, as auxiliary windows do.
    fn set_collection_behavior(&self, window: RawWindowHandle) -> PlatformResult<()>;
    /// Enables or disables the title bar's close button, for a window
    /// that is not allowed to close right now.
    fn set_close_enabled(&self, window: RawWindowHandle, enabled: bool) -> PlatformResult<()>;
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
    /// Shows the app again when it is hidden (Cmd+H, or another app's Hide
    /// Others) without activating it. A window ordered front in a hidden
    /// app stays invisible, so a pop-up that must show calls this first. A
    /// no-op where the platform has no hidden apps.
    fn unhide_app(&self) {}
    /// Whether the app is the active one, which owns the keyboard focus.
    /// `false` where the platform has no such state.
    fn app_is_active(&self) -> bool {
        false
    }
    /// The primary screen's backing scale factor.
    fn main_screen_scale(&self) -> f64;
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

/// The `Send + Sync` services.
#[derive(Clone)]
pub struct Platform {
    pub opener: Arc<dyn Opener>,
    pub clipboard: Arc<dyn Clipboard>,
    pub login_item: Arc<dyn LoginItem>,
    pub appearance: Arc<dyn SystemAppearance>,
    pub resources: Arc<dyn Resources>,
    pub single_instance: Arc<dyn SingleInstance>,
    pub bundle: Arc<dyn BundleInstaller>,
    pub app_discovery: Arc<dyn AppDiscovery>,
    pub settings_discovery: Arc<dyn SettingsDiscovery>,
    pub icons: Arc<dyn Icons>,
    pub system: Arc<dyn SystemInfo>,
}

/// The services that live on the main thread.
#[derive(Clone)]
pub struct MainThreadPlatform {
    pub window: Rc<dyn NativeWindow>,
    pub hotkeys: Rc<dyn Hotkeys>,
    pub tray: Rc<dyn Tray>,
    pub key_capture: Rc<dyn KeyCapture>,
    pub alerts: Rc<dyn Alerts>,
}

impl Platform {
    /// Every service refuses with [`PlatformError::Unsupported`].
    pub fn unsupported() -> Self {
        let unsupported = Arc::new(unsupported::Unsupported);
        Self {
            opener: unsupported.clone(),
            clipboard: unsupported.clone(),
            login_item: unsupported.clone(),
            appearance: unsupported.clone(),
            resources: unsupported.clone(),
            single_instance: unsupported.clone(),
            bundle: unsupported.clone(),
            app_discovery: unsupported.clone(),
            settings_discovery: unsupported.clone(),
            icons: unsupported.clone(),
            system: unsupported,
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
            window: unsupported.clone(),
            hotkeys: unsupported.clone(),
            tray: unsupported.clone(),
            key_capture: unsupported.clone(),
            alerts: unsupported,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;
    use std::io;

    use super::*;

    use crate::error_summary::chain;

    #[test]
    fn a_failure_keeps_the_os_error_as_its_source() {
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        let error = PlatformError::failed("Opener::open_url", denied);
        assert_eq!(error.to_string(), "Opener::open_url failed");
        let source = error.source().expect("the failure has a source");
        let io = source
            .downcast_ref::<io::Error>()
            .expect("the source is the io error itself");
        assert_eq!(io.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn the_cause_of_a_failure_comes_out_without_its_operation() {
        let error = PlatformError::failed("Tray::show", "no menu bar");
        assert_eq!(error.into_cause().to_string(), "no menu bar");
    }

    #[test]
    fn an_error_without_a_cause_is_its_own_cause() {
        let error = PlatformError::Cancelled {
            operation: "Bundle::install",
        };
        assert_eq!(
            error.into_cause().to_string(),
            "Bundle::install was cancelled"
        );
    }

    #[test]
    fn a_failure_from_a_message_has_that_message_as_its_source() {
        let error = PlatformError::failed("Tray::show", "no menu bar");
        assert_eq!(chain(&error), "Tray::show failed: no menu bar");
    }

    #[test]
    fn a_failed_swap_names_where_the_previous_version_is_kept() {
        let kept = PlatformError::NotReplaced {
            operation: "BundleInstaller::install",
            source: "Permission denied".into(),
            kept_backup: Some(PathBuf::from("/Applications/T (previous version).app")),
        };
        assert_eq!(
            kept.to_string(),
            "BundleInstaller::install failed, the previous version is kept at \
             /Applications/T (previous version).app"
        );
        assert_eq!(
            chain(&kept).rsplit_once(": ").map(|(_, root)| root),
            Some("Permission denied")
        );
    }

    #[test]
    fn a_failed_swap_without_a_backup_names_only_the_operation() {
        let not_replaced = PlatformError::NotReplaced {
            operation: "BundleInstaller::install",
            source: "Permission denied".into(),
            kept_backup: None,
        };
        assert_eq!(not_replaced.to_string(), "BundleInstaller::install failed");
    }

    #[test]
    fn the_other_variants_read_as_before() {
        assert_eq!(
            PlatformError::Unsupported {
                operation: "Tray::show"
            }
            .to_string(),
            "Tray::show is not supported on this platform"
        );
        assert_eq!(
            PlatformError::NotMainThread {
                operation: "Tray::show"
            }
            .to_string(),
            "Tray::show must run on the main thread"
        );
        assert_eq!(
            PlatformError::Cancelled {
                operation: "BundleInstaller::install"
            }
            .to_string(),
            "BundleInstaller::install was cancelled"
        );
    }
}
