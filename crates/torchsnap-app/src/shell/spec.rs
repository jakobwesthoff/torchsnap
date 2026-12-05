// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a window is to the registry: its id, how it opens, and the
//! request that names it with its parameters.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, Context, Render, Window, WindowOptions};
use torchsnap_core::error::Cause;
use torchsnap_platform::Rect;

/// One id per kind of window; at most one window of each exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WindowId {
    Launcher,
    Settings,
    Console,
    Update,
    Welcome,
}

impl WindowId {
    /// The label the control channel's `windows` lists, kept from the
    /// Tauri build.
    pub fn label(self) -> &'static str {
        match self {
            Self::Launcher => "main",
            Self::Settings => "settings",
            Self::Console => "devtools",
            Self::Update => "update",
            Self::Welcome => "welcome",
        }
    }
}

impl WindowId {
    /// Every kind of window.
    pub const ALL: [Self; 5] = [
        Self::Launcher,
        Self::Settings,
        Self::Console,
        Self::Update,
        Self::Welcome,
    ];

    /// The title the app gives the window. The window's options (or, for
    /// the launcher, `set_window_title`) and the control channel's
    /// `windows` list both read it here, so a closed window answers with
    /// the title it gets when it opens.
    pub fn title(self) -> &'static str {
        match self {
            Self::Launcher => "Torchsnap",
            Self::Settings => "Torchsnap Settings",
            Self::Console => "Developer Tools",
            Self::Update => "Software Update",
            Self::Welcome => "Welcome to Torchsnap",
        }
    }

    /// The window a control-channel id names: the label `windows` lists
    /// (`main`, `devtools`) or the window's name in lower case
    /// (`launcher`, `console`).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|id| name == id.label() || name.eq_ignore_ascii_case(&format!("{id:?}")))
    }
}

/// How a window comes to the front. The launcher is a panel: it becomes
/// key without activating the app, so the app the user came from stays
/// active (ADR 0072). Every other window activates the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    Activate,
    Panel,
}

/// A request to open a window, with that window's parameters. Callers
/// without a window type at hand (the tray, the host, the control
/// channel) open windows through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenRequest {
    Launcher,
    Settings {
        /// The section to show, such as a gadget id. `None` keeps the
        /// window's current section.
        section: Option<String>,
    },
    Console,
    Update,
    Welcome,
}

impl OpenRequest {
    pub fn window_id(&self) -> WindowId {
        match self {
            Self::Launcher => WindowId::Launcher,
            Self::Settings { .. } => WindowId::Settings,
            Self::Console => WindowId::Console,
            Self::Update => WindowId::Update,
            Self::Welcome => WindowId::Welcome,
        }
    }
}

/// Why a window did not open.
#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    /// No window registered for the id.
    #[error("no window is registered as {0:?}")]
    NotRegistered(WindowId),
    /// The request does not carry the parameters the window takes.
    #[error("the request does not open {0:?}")]
    WrongRequest(WindowId),
    /// The window is registered but not open.
    #[error("the {0:?} window is not open")]
    NotOpen(WindowId),
    /// This build cannot render windows to an image.
    #[error(
        "this build cannot render a window to an image; build with the `window-screenshot` feature"
    )]
    NoRenderer,
    /// The window says it cannot open right now (`WindowSpec::unavailable`).
    #[error("the {window:?} window did not open: {reason}")]
    Unavailable { window: WindowId, reason: String },
    /// The registry held a handle to a window that no longer exists.
    #[error("the {window:?} window did not open: the window was gone; the next open creates it")]
    Gone { window: WindowId },
    /// A panel opened but could not be placed and shown.
    #[error("the {window:?} window did not open: the panel could not be placed and shown")]
    NotShown { window: WindowId },
    /// GPUI refused to open or draw the window.
    #[error("the {window:?} window did not open")]
    OpenFailed {
        window: WindowId,
        #[source]
        source: Cause,
    },
    /// The screenshot of the window could not be written.
    #[error("the {window:?} window did not open: cannot write {}", path.display())]
    ScreenshotNotWritten {
        window: WindowId,
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },
}

/// How long a window takes to fade in when it opens and to fade out
/// before it closes. See [`crate::shell::fade`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FadeSpec {
    pub fade_in: Duration,
    pub fade_out: Duration,
}

/// A window the registry opens, focuses and closes.
pub trait WindowSpec: Render + Sized + 'static {
    const ID: WindowId;
    const PRESENTATION: Presentation;
    /// What the window opens with, such as the settings section.
    type Params: 'static;
    /// Set for a transparent, borderless panel that fades: the registry
    /// then fades it in when it opens and `fade::close_faded` fades it
    /// out. The window draws the fade with `motion::window_fade`.
    const FADE: Option<FadeSpec> = None;

    /// The parameters `request` carries for this window, `None` when it
    /// names another window.
    fn params(request: OpenRequest) -> Option<Self::Params>;
    fn options(params: &Self::Params, cx: &App) -> WindowOptions;
    /// The frame of a `Panel` window on the work area of the screen it
    /// opens on, in the platform's global coordinates. `None` leaves the
    /// window where its options put it.
    fn place(&mut self, _work_area: Rect) -> Option<Rect> {
        None
    }
    fn build(params: Self::Params, window: &mut Window, cx: &mut Context<Self>) -> Self;
    /// The window is open and was asked for again.
    fn reopen(&mut self, params: Self::Params, window: &mut Window, cx: &mut Context<Self>);
    /// The window was fading out to close and is shown again instead, so
    /// it brings its view back to what a fresh window shows. Called only
    /// then, never for a window that was open all along.
    fn revive(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// Runs first on every request to open the window, before it is created,
    /// brought back from a fade-out or found open. What the new window
    /// builds on belongs here, such as a system setting the fade reads.
    fn before_open(_cx: &mut App) {}
    /// Why the window cannot open now, `None` when it can. A window that
    /// exists only while a setting is on says so here.
    fn unavailable(_cx: &App) -> Option<String> {
        None
    }
    /// Whether a close that is not forced may proceed.
    fn may_close(&self, _cx: &App) -> bool {
        true
    }
    /// Structured state for the control channel's `window.snapshot`.
    fn snapshot(&self, cx: &App) -> serde_json::Value;
    /// `snapshot` for a window whose state includes facts only the
    /// `Window` knows, such as which control has focus. The registry calls
    /// this one.
    fn snapshot_in_window(&self, _window: &Window, cx: &App) -> serde_json::Value {
        self.snapshot(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use torchsnap_core::error::{Chain, find_source};

    #[test]
    fn a_window_is_named_by_its_label_or_its_lower_case_name() {
        let names = [
            ("main", WindowId::Launcher),
            ("launcher", WindowId::Launcher),
            ("Launcher", WindowId::Launcher),
            ("settings", WindowId::Settings),
            ("devtools", WindowId::Console),
            ("console", WindowId::Console),
            ("update", WindowId::Update),
            ("welcome", WindowId::Welcome),
        ];
        for (name, id) in names {
            assert_eq!(WindowId::from_name(name), Some(id), "{name}");
        }
    }

    #[test]
    fn every_window_kind_has_its_label_and_title() {
        let listed: Vec<(&str, &str)> = WindowId::ALL
            .into_iter()
            .map(|id| (id.label(), id.title()))
            .collect();

        assert_eq!(
            listed,
            [
                ("main", "Torchsnap"),
                ("settings", "Torchsnap Settings"),
                ("devtools", "Developer Tools"),
                ("update", "Software Update"),
                ("welcome", "Welcome to Torchsnap"),
            ]
        );
    }

    #[test]
    fn a_shell_error_words_itself_as_it_always_did() {
        let window = WindowId::Console;
        let texts = [
            (
                ShellError::NotRegistered(window),
                "no window is registered as Console",
            ),
            (
                ShellError::WrongRequest(window),
                "the request does not open Console",
            ),
            (
                ShellError::NotOpen(window),
                "the Console window is not open",
            ),
            (
                ShellError::NoRenderer,
                "this build cannot render a window to an image; build with the \
                 `window-screenshot` feature",
            ),
            (
                ShellError::Unavailable {
                    window,
                    reason: "collection is off".into(),
                },
                "the Console window did not open: collection is off",
            ),
            (
                ShellError::Gone { window },
                "the Console window did not open: the window was gone; the next open creates it",
            ),
            (
                ShellError::NotShown { window },
                "the Console window did not open: the panel could not be placed and shown",
            ),
        ];
        for (error, text) in texts {
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn an_open_failure_keeps_the_cause_after_the_colon() {
        let error = ShellError::OpenFailed {
            window: WindowId::Console,
            source: anyhow::anyhow!("no display").into(),
        };

        assert_eq!(error.to_string(), "the Console window did not open");
        assert_eq!(
            Chain(&error).to_string(),
            "the Console window did not open: no display"
        );
    }

    #[test]
    fn a_screenshot_that_cannot_be_written_names_the_file_and_keeps_the_image_error() {
        let cause = image::ImageError::IoError(std::io::Error::other("disk full"));
        let cause_text = cause.to_string();
        let error = ShellError::ScreenshotNotWritten {
            window: WindowId::Console,
            path: "/tmp/x.png".into(),
            source: cause,
        };

        assert_eq!(
            Chain(&error).to_string(),
            format!("the Console window did not open: cannot write /tmp/x.png: {cause_text}")
        );
        assert!(find_source::<image::ImageError>(&error).is_some());
    }

    #[test]
    fn an_unknown_or_empty_name_is_no_window() {
        assert_eq!(WindowId::from_name("nope"), None);
        assert_eq!(WindowId::from_name(""), None);
    }

    #[test]
    fn every_label_names_its_own_window() {
        for id in [
            WindowId::Launcher,
            WindowId::Settings,
            WindowId::Console,
            WindowId::Update,
            WindowId::Welcome,
        ] {
            assert_eq!(WindowId::from_name(id.label()), Some(id));
        }
    }
}
