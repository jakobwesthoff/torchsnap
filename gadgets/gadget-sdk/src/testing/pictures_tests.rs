// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_blob_is_refused_when_it_is_missing_or_over_64_mib() {
    assert_eq!(refusal_of(None).as_deref(), Some("is not stored"));
    assert_eq!(refusal_of(Some(64 * 1024 * 1024)), None);
    assert_eq!(
        refusal_of(Some(64 * 1024 * 1024 + 1)).as_deref(),
        Some("has 67108865 bytes, over the 64 MiB a picture may have")
    );
}
