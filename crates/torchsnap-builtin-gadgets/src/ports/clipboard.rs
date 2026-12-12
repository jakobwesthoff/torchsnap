// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Origin Port
//
// Where the content on the clipboard comes from, as the clipboard
// manager gadget needs to know it: from Torchsnap's own paste-back,
// from an app that marked it as sensitive (a password manager), or
// from the user.
//
// The watcher thread calls these on every clipboard change to
// decide whether to record the entry.
// =========================================================

/// Where the content on the clipboard comes from.
///
/// Implementations read the marks apps put next to the content, which
/// clipboard-rs does not expose through its cross-platform API.
pub trait ClipboardOrigin: Send + Sync {
    /// Whether the current clipboard contents are marked as
    /// sensitive (e.g., a password manager's concealed field).
    /// The watcher should skip recording sensitive entries.
    fn is_sensitive(&self) -> bool;

    /// Whether the current clipboard contents were written by
    /// Torchsnap itself (via `mark_self_written`). The watcher
    /// should skip recording self-written entries to avoid
    /// duplicating paste-back operations.
    fn is_self_written(&self) -> bool;

    /// The pasteboard type that marks the clipboard as written by
    /// Torchsnap. The paste writes an empty item of this type together
    /// with the content, so the marker lands atomically with it and the
    /// watcher cannot see the change before the marker is there. `None`
    /// when the platform has no such marker.
    fn ownership_marker_type(&self) -> Option<&str>;
}
