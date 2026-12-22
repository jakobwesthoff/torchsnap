// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutsPort`, the way into core's record of why global shortcuts are
//! not registered, and to the gadgets' shortcuts for a launch that triggers
//! one.

use std::collections::BTreeMap;

use futures::stream::BoxStream;
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;

pub trait ShortcutsPort: Send + Sync + 'static {
    /// Why shortcuts of the latest registration are not active, by the
    /// settings key that stores the combo. A shortcut that works has no
    /// entry.
    fn problems(&self) -> BTreeMap<String, ShortcutProblem>;

    /// One item whenever the problems may have changed, and one after the
    /// stream fell behind. Either way the receiver reads `problems` again.
    ///
    /// Callers subscribe before their first `problems` call: a change
    /// announced between the two is then on the stream instead of lost.
    fn changes(&self) -> BoxStream<'static, ()>;

    /// Asks the host to register the shortcuts again and judge them anew.
    /// The outcome arrives through `changes`.
    fn reregister(&self);

    /// Does what a press of the shortcut `shortcut` of `gadget` does,
    /// without waiting for it. A name no running gadget has is only logged.
    fn trigger(&self, gadget: String, shortcut: String);
}
