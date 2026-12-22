// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn api(text: &str) -> Result<String, Error> {
    api_of_wit(text, Path::new("torchsnap-gadget.wit"))
}

#[test]
fn the_api_is_major_and_minor_of_the_gadget_package() {
    let wit = "/// docs\npackage torchsnap:gadget@0.3.0;\n\ninterface x {}\n";
    assert_eq!(api(wit).expect("parses"), "0.3");
}

#[test]
fn it_follows_the_package_version_of_the_wit_file() {
    assert_eq!(
        api("package torchsnap:gadget@1.12.4;\n").expect("parses"),
        "1.12"
    );
}

#[test]
fn a_pre_release_suffix_does_not_reach_the_api() {
    assert_eq!(
        api("package torchsnap:gadget@0.11.0-rc.1;\n").expect("parses"),
        "0.11"
    );
}

#[test]
fn a_wit_file_without_a_package_line_is_refused() {
    let error = api("interface x {}\n").expect_err("no package line");
    assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
    assert!(
        error.to_string().contains("torchsnap-gadget.wit"),
        "{error}"
    );
}

#[test]
fn the_host_package_is_not_the_gadget_package() {
    let error = api("package torchsnap:host@0.3.0;\n").expect_err("wrong package");
    assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
}

#[test]
fn a_package_line_inside_a_comment_does_not_count() {
    let error = api("// package torchsnap:gadget@9.9.0;\n").expect_err("only a comment");
    assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
}

#[test]
fn a_version_without_a_minor_is_refused() {
    let error = api("package torchsnap:gadget@1;\n").expect_err("no minor");
    assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
}
