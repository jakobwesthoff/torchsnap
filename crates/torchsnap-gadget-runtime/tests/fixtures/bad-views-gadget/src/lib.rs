// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Two views under one name, which the host refuses when the gadget
// describes them.

use torchsnap_gadget_sdk::prelude::*;

struct BadViews;

impl Gadget for BadViews {
    type Msg = String;

    fn start(_context: StartContext) -> Result<(Self, Cmd<String>), String> {
        Ok((BadViews, Cmd::none()))
    }
}

struct First;
struct Second;

impl View for First {
    const NAME: &'static str = "twin";
    type Context = BadViews;
    type Msg = String;

    fn open(_: &BadViews, _: OpenRequest) -> Result<(Self, Cmd<String>), String> {
        Ok((First, Cmd::none()))
    }

    fn update(&mut self, _: &BadViews, _: Event<String>) -> Cmd<String> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<String> {
        text("first")
    }
}

impl View for Second {
    const NAME: &'static str = "twin";
    type Context = BadViews;
    type Msg = String;

    fn open(_: &BadViews, _: OpenRequest) -> Result<(Self, Cmd<String>), String> {
        Ok((Second, Cmd::none()))
    }

    fn update(&mut self, _: &BadViews, _: Event<String>) -> Cmd<String> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<String> {
        text("second")
    }
}

fn text(text: &str) -> ui::Primitive<String> {
    ui::Primitive::from(ui::primitives::TextProps {
        text: ui::Block::sanitized(text),
        ..Default::default()
    })
}

torchsnap_gadget_sdk::define_gadget!(BadViews, views: [First, Second]);
