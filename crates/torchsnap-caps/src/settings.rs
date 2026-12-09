// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SettingsCap
//
// Type alias for GadgetSettings, which the gadget bundle hands to
// native and WASM gadgets. Its tests live next to it in
// `settings/mod.rs`.
// =========================================================

pub type SettingsCap = torchsnap_base::settings::GadgetSettings;
