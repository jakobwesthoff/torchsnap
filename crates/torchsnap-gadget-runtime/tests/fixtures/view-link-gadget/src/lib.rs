// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// View link gadget
//
// One view that is a markdown document with a single https link, for the
// tests of what a view's link and effects do in the host. The manifest
// grants the scheme of the link.
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

struct ViewLinkGadget;

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {}

impl Gadget for ViewLinkGadget {
    type Msg = Msg;

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((ViewLinkGadget, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<Msg>) -> Cmd<Msg> {
        Cmd::none()
    }
}

struct DocsView;

impl View for DocsView {
    const NAME: &'static str = "docs";
    const PREFIX: Option<&'static str> = Some("dd ");
    type Context = ViewLinkGadget;
    type Msg = Msg;

    fn open(_gadget: &ViewLinkGadget, _request: OpenRequest) -> Result<(Self, Cmd<Msg>), String> {
        Ok((DocsView, Cmd::report_problem("the docs are stale")))
    }

    fn update(&mut self, _gadget: &ViewLinkGadget, _event: Event<Msg>) -> Cmd<Msg> {
        Cmd::none()
    }

    /// The markdown inside a div keyed `md`, since a markdown node takes no
    /// key of its own.
    fn view(&self) -> ui::Primitive<Msg> {
        ui::Primitive::from(ui::primitives::DivProps {
            key: Some("md".into()),
            children: vec![ui::Primitive::from(ui::primitives::MarkdownProps {
                source: ui::Block::sanitized("[docs](https://example.com/docs)"),
            })],
            ..ui::primitives::DivProps::default()
        })
    }
}

torchsnap_gadget_sdk::define_gadget!(ViewLinkGadget, views: [DocsView]);
