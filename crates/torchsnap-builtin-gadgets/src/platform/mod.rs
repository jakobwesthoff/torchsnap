// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Platform Abstraction
//
// What the core needs from the operating system is expressed through
// traits that the embedding application implements over its platform
// services (`torchsnap-platform`) and hands in: the clipboard
// introspection of the clipboard gadget, the discoveries of installed
// applications and system settings, the script runner of the system
// commands and, in the icon cache, the lookup of an application's
// icon.
// =========================================================

pub mod clipboard;
pub mod icon;
pub mod installed_apps;
pub mod scripts;
pub mod settings_discovery;
