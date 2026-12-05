// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn an_unterminated_reference_reads_the_same_as_its_resolve_error() {
    let tokenized = iter_variable_tokens("a ${home")
        .find_map(Result::err)
        .expect("the reference is never closed");

    assert_eq!(
        tokenized.to_string(),
        "unterminated `${...}` reference at `${home`"
    );
}

#[test]
fn a_drive_letter_with_either_separator_is_a_windows_drive_path() {
    for path in ["C:\\Users\\x", "d:/data", "Z:\\"] {
        assert!(is_windows_drive_path(path), "{path}");
    }
    for path in ["C:", "C:x", "/C:/x", "1:/x", "${home}/x", "", "CC:/x"] {
        assert!(!is_windows_drive_path(path), "{path}");
    }
}
