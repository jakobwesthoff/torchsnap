// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_bundle_that_does_not_exist_fails_with_opens_report() {
    let error = MacLaunch
        .launch(Path::new("/no/such/App.app"), &OpenLimit::none())
        .expect_err("open(1) exits with an error");

    let text = format!("{:#}", anyhow::Error::new(error));
    assert!(text.contains("AppLauncher::launch"), "{text}");
    assert!(text.contains("open exited with"), "{text}");
}
