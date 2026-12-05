// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_core::gadget_source::source::ArchiveSource;
use torchsnap_core::wasm::manifest::test_helpers::archive_with_manifest;

#[test]
fn user_gadgets_carry_their_manifest_and_source_form() {
    let (_dir, archive) = archive_with_manifest("weather", "1.2.0", "");
    let source: Arc<dyn GadgetSource> =
        Arc::new(ArchiveSource::open(&archive).expect("archive opens"));
    let kinds = HashMap::from([
        ("weather".to_string(), GadgetSourceKind::User),
        ("clipboard-manager".to_string(), GadgetSourceKind::Builtin),
    ]);
    let sources = HashMap::from([("weather".to_string(), source)]);

    let registered = RegisteredGadgets::from_host(kinds, &sources);

    assert!(matches!(
        registered.get("weather"),
        Some(Registration::User { manifest, is_directory: false }) if manifest.gadget.version == "1.2.0"
    ));
    assert!(matches!(
        registered.get("clipboard-manager"),
        Some(Registration::Builtin)
    ));
}

#[test]
fn user_gadget_without_a_loaded_source_is_left_out() {
    let kinds = HashMap::from([("weather".to_string(), GadgetSourceKind::User)]);

    let registered = RegisteredGadgets::from_host(kinds, &HashMap::new());

    assert!(registered.get("weather").is_none());
}
