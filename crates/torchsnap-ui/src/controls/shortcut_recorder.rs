// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shortcut recorder's view of the keyboard.

/// What the recorder needs from the operating system. `torchsnap-ui` cannot
/// name the platform crate, so the recorder's caller supplies this.
pub trait KeySource {
    /// The virtual key code of the key event being dispatched. Read inside
    /// the key callback only.
    fn physical_code(&self) -> Option<u16>;
    /// The accelerator name of that key (`A` for the A key, `Space`), which
    /// follows the physical key on every keyboard layout. `None` for
    /// modifiers and for keys no global shortcut can use.
    fn physical_name(&self) -> Option<&'static str>;
    /// Starts a recording: the current shortcuts stop firing, so a
    /// combination that is registered reaches the recorder.
    fn pause_hotkeys(&self);
    /// Ends the recording and registers the shortcuts again.
    fn resume_hotkeys(&self);
}
