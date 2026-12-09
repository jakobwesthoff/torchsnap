// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget UI model crate lives in the `gadgets/` workspace and is a
//! path dependency of the gadget host. This test builds a value of it in the root
//! workspace, so a broken path or a lockfile clash fails here.

use torchsnap_gadget_ui::{Cmd, Effect, Never};

#[test]
fn core_builds_values_of_the_model_crate() {
    let cmd = Cmd::<Never>::batch([Cmd::dismiss(), Cmd::show_message("done")]);
    assert_eq!(
        cmd.effects(),
        [Effect::Dismiss, Effect::ShowMessage("done".into())]
    );
    assert_eq!(torchsnap_ui_kit::text::clean_text("a\u{202e}b"), "ab");
}
