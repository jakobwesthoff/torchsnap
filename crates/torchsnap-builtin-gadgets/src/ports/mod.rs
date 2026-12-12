// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Ports
//
// What the built-in gadgets need from the operating system, each as a
// trait in the gadgets' own terms. The embedding application
// implements them over its platform services (`torchsnap-platform`)
// and hands them in, so this crate never depends on the platform
// crate (ADR 33): the clipboard origin of the clipboard gadget, the
// discoveries of installed applications and system settings, the
// actions of the system commands and the icon of an application
// or a settings pane.
// =========================================================

pub mod clipboard;
pub mod icon;
pub mod installed_apps;
pub mod settings_discovery;
pub mod system_actions;
