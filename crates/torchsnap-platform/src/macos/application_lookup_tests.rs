// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn finder_resolves_to_its_bundle() {
    let path = MacApplicationLookup
        .path_for_bundle_identifier("com.apple.finder")
        .expect("LaunchServices answers")
        .expect("Finder is registered on every Mac");

    assert!(path.ends_with("Finder.app"), "{}", path.display());
    assert!(path.exists());
}

#[test]
fn an_unregistered_identifier_resolves_to_nothing() {
    let path = MacApplicationLookup
        .path_for_bundle_identifier("app.torchsnap.no-such-application")
        .expect("LaunchServices answers");

    assert_eq!(path, None);
}
