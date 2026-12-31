// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Transform gadget
//
// On the settings action `convert` it reads what a picture of
// 8 by 6 pixels says about itself, writes a smaller one and
// logs both. It declares no permission.
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::images::{self, ImageSize, OutputFormat};
use torchsnap_gadget_sdk::info;
use torchsnap_gadget_sdk::prelude::*;

/// A PNG of 8 by 6 grey pixels.
const PICTURE: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\
    \x00\x00\x00\x08\x00\x00\x00\x06\x08\x02\x00\x00\x00\x71\x67\x48\
    \xac\x00\x00\x00\x0f\x49\x44\x41\x54\x78\xda\x63\x70\xc0\x01\x18\
    \x06\x52\x02\x00\x8d\x2c\x24\x01\xd8\x12\x1d\x64\x00\x00\x00\x00\
    \x49\x45\x4e\x44\xae\x42\x60\x82";

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {}

#[derive(Default)]
struct Transformer;

async fn convert() {
    let picture = Blob::from_bytes(PICTURE);
    info!("source: {:?}", images::info(&picture));
    let within = ImageSize {
        width: 4,
        height: 4,
    };
    match images::transform(&picture, OutputFormat::WebpLossless, Some(within)).await {
        Ok(new) => info!(
            "new: {}x{} {:?}",
            new.size.width,
            new.size.height,
            images::info(&new.content)
        ),
        Err(error) => info!("failed: {error}"),
    }
}

impl Gadget for Transformer {
    type Msg = Msg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Self, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::SettingsAction(item) if item == "convert" => {
                Cmd::run("convert", async {
                    convert().await;
                    Ok(())
                })
            }
            _ => Cmd::none(),
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(Transformer);
