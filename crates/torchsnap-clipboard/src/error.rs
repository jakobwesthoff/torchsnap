// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one error type of the crate. Each message is the step that failed,
//! in the imperative (ADR 103).

/// What a watch or a write of any backend returns in `Err`.
#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    #[error("there is nothing to write")]
    NothingToWrite,
    #[error("write {0:?}, which is no picture type of the system")]
    NoPictureType(String),
    #[error("start a clipboard thread")]
    ThreadStart(#[source] std::io::Error),

    #[cfg(target_os = "linux")]
    #[error("connect to the X server")]
    X11Connect(#[source] x11rb::errors::ConnectError),
    #[cfg(target_os = "linux")]
    #[error("the X server has no XFixes extension")]
    XFixesMissing,
    #[cfg(target_os = "linux")]
    #[error("talk to the X server")]
    X11(#[source] x11rb::errors::ReplyOrIdError),
    #[cfg(target_os = "linux")]
    #[error("the X11 clipboard owner thread ended")]
    X11OwnerEnded,
    #[cfg(target_os = "linux")]
    #[error("the X11 clipboard owner thread did not finish in time")]
    X11OwnerTimedOut,
    #[cfg(target_os = "linux")]
    #[error("the compositor offers no data-control clipboard")]
    DataControlUnavailable(#[source] wl_clipboard_rs::paste::Error),
    #[cfg(target_os = "linux")]
    #[error("watch the data-control clipboard")]
    DataControlWatch(#[source] wl_clipboard_rs::paste::Error),
    #[cfg(target_os = "linux")]
    #[error("put the content on the data-control clipboard")]
    DataControlCopy(#[source] wl_clipboard_rs::copy::Error),

    #[cfg(target_os = "macos")]
    #[error("write to the pasteboard")]
    Pasteboard(#[source] Box<dyn std::error::Error + Send + Sync>),
}
