// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The harness refuses a view name the host refuses.

use torchsnap_gadget_ui::Cmd;

use super::start;
use crate::{Gadget, GadgetEvent, GadgetViews, StartContext, ViewInfo};

/// A gadget whose only view is called `NAME`.
struct Named<const BAD: bool>;

impl<const BAD: bool> Gadget for Named<BAD> {
    type Msg = ();

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<()>), String> {
        Ok((Named, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<()>) -> Cmd<()> {
        Cmd::none()
    }
}

impl<const BAD: bool> GadgetViews for Named<BAD> {
    fn views() -> Vec<ViewInfo> {
        let name = if BAD { "Bad_Name" } else { "good-name" };
        vec![ViewInfo::new(name, None, false)]
    }
}

#[test]
fn a_view_name_outside_the_id_rule_fails_the_start() {
    let error = start::<Named<true>>().err().expect("the name is refused");
    assert_eq!(
        error,
        "view id `Bad_Name` is not valid: use lowercase letters, digits and hyphens between them"
    );
}

#[test]
fn a_view_name_that_follows_the_id_rule_starts() {
    start::<Named<false>>().expect("the name is fine");
}
