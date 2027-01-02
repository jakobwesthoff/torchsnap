// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn could_not_says_what_failed_and_keeps_the_code() {
    for error in [
        ControlError::InvalidState {
            message: "the launcher is not open".to_string(),
        },
        ControlError::Internal {
            message: "the launcher is not open".to_string(),
        },
        ControlError::Unanswered {
            message: "the launcher is not open".to_string(),
        },
    ] {
        let code = error.code();

        let named = error.could_not("press 'enter'");

        assert_eq!(named.code(), code);
        assert_eq!(
            named.message(),
            "Could not press 'enter': the launcher is not open"
        );
    }
}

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
