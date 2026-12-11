// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `torchsnap` binary: the start steps before GPUI runs (architecture
//! section 5.6, steps 1 to 5), then [`start::run`] inside the run closure.
//!
//! Environment:
//! - `TORCHSNAP_RESOURCE_DIR`: a directory laid out like the resource
//!   directory of an install (`Contents/Resources`, `share/torchsnap`),
//!   read before the install's own.
//! - `TORCHSNAP_REPO_ROOT`: the checkout the mascot export and the bundled
//!   gadgets come from in a debug build, by default the one it was built
//!   from. A release build has no checkout fallback.
//! - `TORCHSNAP_GPUI_SHOW`, `TORCHSNAP_GPUI_QUERY`: see
//!   `windows::launcher::init`.

use torchsnap_app::start::{self, AppStart};
use torchsnap_app::{bridge, helper_check, platform, single_instance, update};

fn main() {
    if let Some(code) = update::verify_mode() {
        std::process::exit(code);
    }
    if let Some(code) = helper_check::run() {
        std::process::exit(code);
    }
    if let Some(code) = single_instance::guard() {
        std::process::exit(code);
    }

    // The app lives on without windows: the launcher closes on every
    // hide, and a later start or shortcut opens it again. GPUI's default
    // quits with the last window everywhere but on macOS.
    let application = gpui_platform::application()
        .with_assets(torchsnap_ui::assets::HeroIconAssets::new())
        .with_quit_mode(gpui::QuitMode::Explicit);
    let application = platform::start_accessory(application);
    let application = bridge::open_intake::register(application);
    let application = bridge::on_reopen(application);

    application.run(|cx| {
        // A start that cannot go on ends the process itself, after it has
        // told the user (`start::AppStart::start_failed`): an alert opened
        // from inside this closure would run while the `App` is borrowed.
        start::run(&mut AppStart::default(), cx);
    });
}
