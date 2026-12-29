// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Things of the system a user can open by name: the installed applications
//! and the pages of the system settings. List them and open one.
//!
//! The manifest names each kind the gadget may use under
//! `[permissions] launchables`. [`list`] runs inside a task. It reads the
//! system again on each call, which can take seconds, so keep the list and
//! ask again only when it may be out of date. A row shows the icon of an
//! entry as [`Icon::Launchable`](crate::Icon::Launchable):
//!
//! ```ignore
//! Cmd::task("list", async {
//!     Msg::Listed(launchables::list(LaunchableKind::Application).await.map_err(|e| e.to_string()))
//! })
//! ```

use serde::{Deserialize, Serialize};
use torchsnap_ui_kit::LaunchableIcon;

use crate::executor::{RequestError, awaited, settled};
use crate::imports::launchables as imports;
use crate::torchsnap::host::launchables as wit;

/// What to list. Later versions may add kinds.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LaunchableKind {
    Application,
    SettingsPane,
}

impl LaunchableKind {
    /// The name the manifest writes under `[permissions] launchables`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::SettingsPane => "settings-pane",
        }
    }
}

impl From<wit::LaunchableKind> for LaunchableKind {
    fn from(kind: wit::LaunchableKind) -> Self {
        match kind {
            wit::LaunchableKind::Application => Self::Application,
            wit::LaunchableKind::SettingsPane => Self::SettingsPane,
        }
    }
}

impl From<LaunchableKind> for wit::LaunchableKind {
    fn from(kind: LaunchableKind) -> Self {
        match kind {
            LaunchableKind::Application => Self::Application,
            LaunchableKind::SettingsPane => Self::SettingsPane,
        }
    }
}

/// One application or one page of the system settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launchable {
    /// Names it within its kind, the same after a restart, and is fit to be
    /// the key of a row. Hand it back to [`open`] unchanged and read nothing
    /// from it.
    pub id: String,
    pub name: String,
    /// Further texts a search finds it by.
    pub keywords: Vec<String>,
    /// Its file, for a kind that has one, to show or to reveal.
    pub path: Option<String>,
    /// Its icon, which belongs to the list it came with, so don't store it.
    /// Until the host has drawn it, a row shows a glyph in its place.
    pub icon: LaunchableIcon,
}

impl From<wit::Launchable> for Launchable {
    fn from(launchable: wit::Launchable) -> Self {
        Self {
            id: launchable.id,
            name: launchable.name,
            keywords: launchable.keywords,
            path: launchable.path,
            icon: LaunchableIcon::new(launchable.icon.reference),
        }
    }
}

impl From<Launchable> for wit::Launchable {
    fn from(launchable: Launchable) -> Self {
        Self {
            id: launchable.id,
            name: launchable.name,
            keywords: launchable.keywords,
            path: launchable.path,
            icon: wit::LaunchableIcon {
                reference: launchable.icon.as_str().to_owned(),
            },
        }
    }
}

wit_error! {
    mirrors wit::LaunchablesError;
    /// Why a list or an open failed.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum LaunchablesError {
        /// The manifest does not grant the kind, or an open followed no
        /// recent user action.
        Denied(why: String) => "permission denied: {why}",
        /// The system reported a failure, or the last list holds no such id.
        /// The text is what the host said.
        Other(why: String) => "{why}",
    }
}

/// Everything of `kind`, inside a task. A kind the manifest does not name,
/// and a second list of a kind while one still runs, are a
/// [`RequestError::Rejected`]. Dropping the future stops the wait, not the
/// scan.
pub async fn list(kind: LaunchableKind) -> Result<Vec<Launchable>, RequestError<LaunchablesError>> {
    let started = imports::start_list(kind.into());
    settled(awaited::<Result<Vec<Launchable>, LaunchablesError>>(started).await)
}

/// Open the launchable `id` of `kind` from the last list. The call follows a
/// user action within 30 seconds.
pub fn open(kind: LaunchableKind, id: &str) -> Result<(), LaunchablesError> {
    imports::open(kind.into(), id).map_err(Into::into)
}

#[cfg(test)]
#[path = "launchables_tests.rs"]
mod tests;
