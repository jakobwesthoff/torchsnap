// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::{Denial, Listed, denials};

/// A function a later SQLite adds is denied without being named anywhere.
#[test]
fn a_function_nobody_listed_is_denied_at_every_number_of_arguments() {
    let listed = [
        Listed {
            name: "sqlite_future".to_owned(),
            builtin: true,
            arguments: 2,
            encoding: "utf8".to_owned(),
        },
        Listed {
            name: "sqlite_future".to_owned(),
            builtin: true,
            arguments: 3,
            encoding: "utf8".to_owned(),
        },
        Listed {
            name: "lower".to_owned(),
            builtin: true,
            arguments: 1,
            encoding: "utf8".to_owned(),
        },
    ];

    let denied = denials(&listed);

    let future: Vec<&Denial> = denied
        .iter()
        .filter(|denial| denial.name == "sqlite_future")
        .collect();
    assert_eq!(
        future,
        [&Denial {
            name: "sqlite_future".to_owned(),
            arguments: -1,
            encoding: rusqlite::ffi::SQLITE_UTF8,
        }]
    );
    assert!(
        denied.iter().all(|denial| denial.name != "lower"),
        "{denied:?}"
    );
}

/// An extension's function is replaced at the number of arguments it was
/// registered with: one for any number would lose against it.
#[test]
fn an_extension_s_function_is_denied_at_its_own_number_of_arguments() {
    let listed = [
        Listed {
            name: "rtreecheck".to_owned(),
            builtin: false,
            arguments: -1,
            encoding: "utf8".to_owned(),
        },
        Listed {
            name: "fts3_tokenizer".to_owned(),
            builtin: false,
            arguments: 2,
            encoding: "utf8".to_owned(),
        },
    ];

    let denied = denials(&listed);

    assert!(
        denied.contains(&Denial {
            name: "fts3_tokenizer".to_owned(),
            arguments: 2,
            encoding: rusqlite::ffi::SQLITE_UTF8,
        }),
        "{denied:?}"
    );
    assert!(
        denied.contains(&Denial {
            name: "rtreecheck".to_owned(),
            arguments: -1,
            encoding: rusqlite::ffi::SQLITE_UTF8,
        }),
        "{denied:?}"
    );
}
