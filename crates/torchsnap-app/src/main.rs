// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `torchsnap` binary: the start steps before GPUI runs (architecture
//! section 5.6, steps 1 to 5), then [`start::run`] inside the run closure.
//!
//! Environment:
//! - `TORCHSNAP_RESOURCE_DIR`: a directory laid out like
//!   `Contents/Resources`, read before the bundle's own.
//! - `TORCHSNAP_REPO_ROOT`: the checkout the mascot export and the bundled
//!   gadgets come from in a debug build, by default the one it was built
//!   from. A release build has no checkout fallback.
//! - `TORCHSNAP_GPUI_SHOW`, `TORCHSNAP_GPUI_QUERY`: see
//!   `windows::launcher::init`.

#[cfg(target_os = "macos")]
use gpui::WindowingRequest;
use torchsnap_app::start::{self, AppStart};
use torchsnap_app::{bridge, helper_check, single_instance, update};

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

    // Headless on macOS means the Accessory policy before the run loop
    // starts: no Dock icon and no menu bar, like the Tauri build (ADR 0004).
    // `platform::init` shows the app as Regular for a moment so window
    // managers attach to it.
    let application = gpui_platform::application()
        .with_assets(torchsnap_ui::assets::HeroIconAssets::new());
    // Only macOS has an activation policy to hold back. On Linux, headless
    // means no display server at all, and the app has no code that
    // switches to windowed later.
    #[cfg(target_os = "macos")]
    let application = application.with_windowing(WindowingRequest::Headless);
    let application = bridge::open_intake::register(application);
    let application = bridge::on_reopen(application);

    application.run(|cx| {
        // A start that cannot go on ends the process itself, after it has
        // told the user (`start::AppStart::start_failed`): an alert opened
        // from inside this closure would run while the `App` is borrowed.
        start::run(&mut AppStart::default(), cx);
    });
}
