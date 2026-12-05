// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `torchsnap` binary: the start steps before GPUI runs (architecture
//! section 5.6, steps 1 to 5), then [`start::run`] inside the run closure.
//!
//! Environment:
//! - `TORCHSNAP_REPO_ROOT`: the repository with the mascot export, by
//!   default the checkout this binary was built from.
//! - `TORCHSNAP_RESOURCE_DIR`: where bundled gadgets are read from (see
//!   `adapters/core.rs`).
//! - `TORCHSNAP_GPUI_SHOW`, `TORCHSNAP_GPUI_QUERY`: see
//!   `windows::launcher::init`.

use gpui::WindowingRequest;
use torchsnap_app::start::{self, AppStart};
use torchsnap_app::{bridge, single_instance, update};

fn main() {
    if let Some(code) = update::verify_mode() {
        std::process::exit(code);
    }
    if let Some(code) = single_instance::guard() {
        std::process::exit(code);
    }

    // Headless on macOS means the Accessory policy before the run loop
    // starts: no Dock icon and no menu bar, like the Tauri build (ADR 0007),
    // and no Dock icon flashing up first. Nothing sets the policy later.
    let application = gpui_platform::application()
        .with_assets(torchsnap_ui::assets::HeroIconAssets::new(
            torchsnap_ui::assets::assets_dir(),
        ))
        .with_windowing(WindowingRequest::Headless);
    let application = bridge::open_intake::register(application);
    let application = bridge::on_reopen(application);

    application.run(|cx| {
        if !start::run(&mut AppStart::default(), cx) {
            std::process::exit(1);
        }
    });
}
