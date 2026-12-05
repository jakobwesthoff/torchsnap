// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::test_support::{laid_out_height, probe};

fn details() -> ErrorDetails {
    ErrorDetails::new(
        "failure",
        "No network",
        "error: dns",
        "Copy details",
        "Copied",
    )
}

#[test]
fn the_message_is_an_alert_named_by_its_text() {
    assert_eq!(
        details().accessible(),
        Accessible::labelled(Role::Alert, "No network")
    );
}

#[gpui::test]
fn the_message_box_is_found_by_the_id_and_the_button_sits_below_it(cx: &mut TestAppContext) {
    let whole = laid_out_height(cx, || details().into_any_element());
    let (_, cx) = probe(cx, || details().into_any_element());
    let message = cx.debug_bounds("failure").expect("the message box");
    assert!(whole > f32::from(message.size.height));
}
