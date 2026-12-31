// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The clipboard history, as a gadget.

mod describe;
mod history;
mod markup;
mod record;
mod search;
mod view;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use torchsnap_gadget_sdk::prelude::*;

pub struct ClipboardGadget;

impl Gadget for ClipboardGadget {
    type Msg = Never;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Never>), String> {
        Ok((ClipboardGadget, Cmd::none()))
    }
}

define_gadget!(ClipboardGadget, views: [view::HistoryView]);
