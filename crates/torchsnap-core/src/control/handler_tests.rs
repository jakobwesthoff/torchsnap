// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn every_variant_displays_its_message_and_keeps_its_code() {
    let cases = [
        (
            ControlError::InvalidState {
                message: "already hidden".into(),
            },
            -1,
        ),
        (
            ControlError::Internal {
                message: "the store failed".into(),
            },
            -3,
        ),
        (
            ControlError::Unanswered {
                message: "no answer in time".into(),
            },
            -4,
        ),
    ];

    for (error, code) in cases {
        assert_eq!(error.to_string(), error.message());
        assert_eq!(error.code(), code);
        let as_error: &dyn std::error::Error = &error;
        assert!(as_error.source().is_none());
    }
}
