// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shows every gallery story in one window:
//! `cargo run -p torchsnap-ui --example gallery`.

use gpui::{Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use torchsnap_ui::assets::{self, HeroIconAssets};
use torchsnap_ui::gallery::{self, Gallery};

fn main() {
    gpui_platform::application()
        .with_assets(HeroIconAssets::new(assets::assets_dir()))
        .run(|cx| {
            assets::init(cx);
            torchsnap_ui::theme::init(cx);

            let bounds = Bounds::centered(None, size(px(900.), px(700.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| Gallery::new(gallery::stories(), window, cx)),
            )
            .expect("the gallery window options are valid");
            cx.activate(true);
        });
}
