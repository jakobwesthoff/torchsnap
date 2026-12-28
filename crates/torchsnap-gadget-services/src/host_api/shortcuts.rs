// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A global shortcut as the embedder registers it, and why one is not.

pub use global_hotkey::hotkey::HotKey as Shortcut;

use torchsnap_base::error::SharedError;

/// Why a shortcut is not registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// No combo is stored for the shortcut.
    Missing,
    /// The stored combo is not a valid accelerator.
    Invalid { combo: String },
    /// A shortcut earlier in the order already has the same combo.
    TakenBy { label: String },
    /// The OS or the shortcut plugin refused to register the combo.
    Rejected { error: SharedError },
}
