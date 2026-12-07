// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_file_item_that_holds_a_record_reads_as_a_picked_file() {
    let fakes = crate::testing::fakes();
    fakes.set_setting(
        "data-file",
        r#"{"name":"de-en.txt","size":28167170,"picked_at":1700000000123}"#,
    );

    assert_eq!(
        picked_file("data-file"),
        Some(PickedFile {
            name: "de-en.txt".into(),
            size: 28_167_170,
            picked_at: 1_700_000_000_123,
        })
    );
}

#[test]
fn a_file_item_without_a_file_reads_as_none() {
    let fakes = crate::testing::fakes();
    assert_eq!(picked_file("data-file"), None, "never set");

    fakes.set_setting("data-file", r#""""#);
    assert_eq!(
        picked_file("data-file"),
        None,
        "the default, no file chosen"
    );

    fakes.set_setting("data-file", "7");
    assert_eq!(picked_file("data-file"), None, "a value that is no record");
}

#[test]
fn the_copy_of_a_file_item_lives_in_the_files_folder_of_the_gadget() {
    let fakes = crate::testing::fakes();
    fakes.set_path_variable("gadget-data", "/data/gadget-home/dictionary");

    assert_eq!(
        picked_file_path("data-file").as_deref(),
        Ok("/data/gadget-home/dictionary/files/data-file")
    );
}

#[test]
fn a_host_without_the_gadget_data_variable_refuses_the_path() {
    crate::testing::fakes();

    assert!(matches!(
        picked_file_path("data-file"),
        Err(crate::path_resolver::ResolveError::UnknownVariable(_))
    ));
}
