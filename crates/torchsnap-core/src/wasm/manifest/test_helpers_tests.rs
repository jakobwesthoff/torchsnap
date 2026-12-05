// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::gadget_source::source::{ArchiveSource, GadgetSource};

#[test]
fn archive_with_manifest_opens_with_the_given_identity() {
    let (_dir, path) = archive_with_manifest("weather", "1.4.0", "");

    let source = ArchiveSource::open(&path).expect("archive should open");
    let gadget = &source.manifest().gadget;
    assert_eq!(gadget.id.as_str(), "weather");
    assert_eq!(gadget.version, "1.4.0");
    assert_eq!(
        source.read_wasm().expect("wasm entry should exist"),
        b"fake wasm"
    );
}

#[test]
fn archive_with_manifest_appends_extra_sections() {
    let (_dir, path) = archive_with_manifest(
        "weather",
        "1.4.0",
        r#"
            [permissions.http]
            origins = ["https://api.example.com"]
            "#,
    );

    let source = ArchiveSource::open(&path).expect("archive should open");
    let permissions = source
        .manifest()
        .permissions
        .as_ref()
        .expect("permissions section should parse");
    assert_eq!(
        permissions.http.as_ref().expect("http section").origins,
        vec!["https://api.example.com"]
    );
}

#[test]
fn write_archive_without_manifest_has_no_manifest_entry() {
    let (_dir, path) = write_archive_without_manifest(&[("gadget.wasm", b"wasm")]);

    assert!(ArchiveSource::open(&path).is_err());
}
