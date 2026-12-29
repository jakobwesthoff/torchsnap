// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The computer's dark mode, which apps follow: read it, set it, or switch
//! to the other one.
//!
//! The manifest asks for it with `[permissions] dark-mode = true`. With that
//! permission a gadget may change it at any time, also from a timer. [`get`]
//! answers at once. [`set`] and [`toggle`] run inside a task and wait until
//! the system made the change, which can take as long as the system waits for
//! the user's consent:
//!
//! ```ignore
//! Cmd::task("dark", async {
//!     Msg::Dark(dark_mode::set(true).await.err().map(|e| e.to_string()))
//! })
//! ```

use crate::executor::{RequestError, StartError, awaited, settled};
use crate::imports::dark_mode as imports;
use crate::torchsnap::host::dark_mode as wit;

wit_error! {
    mirrors wit::DarkModeError;
    /// Why a started change failed.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum DarkModeError {
        /// The system refused or reported a failure. The text is what it
        /// said.
        Failed(why: String) => "{why}",
        /// A failure no case above names.
        Other(why: String) => "{why}",
    }
}

/// Whether dark mode is on. `None` where the computer has no dark mode
/// Torchsnap knows, or where it cannot be read. Each call asks the system, so
/// keep the answer rather than reading it for each search.
pub fn get() -> Option<bool> {
    imports::get()
}

/// Turn dark mode on or off inside a task and wait until the system did it. A
/// second change while one still runs is a [`RequestError::Rejected`].
/// Dropping the future stops the wait, not the change.
pub async fn set(enabled: bool) -> Result<(), RequestError<DarkModeError>> {
    let started = imports::start_set(enabled);
    settled(awaited::<Result<(), DarkModeError>>(started).await)
}

/// Switch dark mode off when it is on, and on when it is off, as [`set`]
/// does. Where [`get`] answers `None`, this is a [`RequestError::Rejected`]
/// and changes nothing.
pub async fn toggle() -> Result<(), RequestError<DarkModeError>> {
    match get() {
        Some(enabled) => set(!enabled).await,
        None => Err(RequestError::Rejected(StartError::Other(
            "dark mode cannot be read on this computer".to_owned(),
        ))),
    }
}

#[cfg(test)]
#[path = "dark_mode_tests.rs"]
mod tests;
