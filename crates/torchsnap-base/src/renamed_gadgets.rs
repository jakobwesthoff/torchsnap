// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadgets of Torchsnap whose id changed, and the one place that
//! knows their old ids.
//!
//! # Why the ids changed
//!
//! The gadget docs ask every author for a reverse-domain id written with
//! hyphens, such as `app-torchsnap-calculator`. Torchsnap's own gadgets
//! follow that rule as well; up to 0.18.0-beta.2 they had short ids such
//! as `calculator` or `app-launcher`. Each of them, the bundled ones, the
//! five compiled into the host and the ones a debug build loads from
//! `gadgets/`, carries an id under Torchsnap's domain `torchsnap.app`:
//! the prefix `app-torchsnap-` before the old name. `app-launcher` is the
//! one exception and becomes `app-torchsnap-launcher`.
//!
//! The template, the starting point an author copies, becomes
//! `com-example-template` and has no row here: what a debug build kept
//! under `template` stays behind.
//!
//! # Why the state has to move
//!
//! The id is the key of everything the host keeps for a gadget: the
//! settings `enabled.<id>` and `gadgets.<id>.*` (shortcuts included), the
//! state tree `gadget-home/<id>/` with the gadget's database, the usage
//! history in `frecency.sqlite3` and the compiled code in
//! `compile-cache/<id>/`. A gadget under a new id finds none of it, and a
//! user who updates would lose the settings, data and history of every
//! gadget Torchsnap ships. So every start moves what a profile still
//! holds under an old id of this table to the new id
//! (`move_renamed_gadgets` in `torchsnap-install`). The compiled code is
//! deleted instead, as it is built again on the next load.
//!
//! # Why an old id stays refused
//!
//! The move runs at every start and takes whatever it finds under an
//! old id. A user gadget that took a freed old id would have its state
//! moved to one of Torchsnap's gadgets. The loader and the install review
//! therefore refuse a user gadget whose id is an old id of this table,
//! and name the new id in the refusal.
//!
//! # ZeroTier is not here
//!
//! ZeroTier's id changed from `zerotier` to `app-torchsnap-zerotier`
//! too. It is not bundled; a user builds and installs it by hand. Its
//! state is not moved. The new build may not take the old one's display
//! name while the old one is installed, so the user uninstalls the old
//! one first, then installs the new build and sets it up again.
//!
//! # Nothing is added to this table
//!
//! Every gadget gets its final id from the start. The table holds the
//! ids of this one rename and grows no further.

/// The gadgets of this repository whose id changed, old id first.
pub const RENAMED_GADGETS: &[(&str, &str)] = &[
    ("calculator", "app-torchsnap-calculator"),
    ("emoji-picker", "app-torchsnap-emoji-picker"),
    ("bangs", "app-torchsnap-bangs"),
    ("open-url", "app-torchsnap-open-url"),
    ("awake", "app-torchsnap-awake"),
    ("dictionary", "app-torchsnap-dictionary"),
    ("calendar", "app-torchsnap-calendar"),
    ("hello-world", "app-torchsnap-hello-world"),
    ("app-launcher", "app-torchsnap-launcher"),
    ("system-preferences", "app-torchsnap-system-preferences"),
    ("builtin-commands", "app-torchsnap-builtin-commands"),
    ("system-commands", "app-torchsnap-system-commands"),
    ("clipboard-manager", "app-torchsnap-clipboard-manager"),
];

/// The id the gadget `old` was renamed to, if `old` is an old id of
/// [`RENAMED_GADGETS`].
pub fn renamed_to(old: &str) -> Option<&'static str> {
    RENAMED_GADGETS
        .iter()
        .find(|(from, _)| *from == old)
        .map(|(_, to)| *to)
}

#[cfg(test)]
#[path = "renamed_gadgets_tests.rs"]
mod tests;
