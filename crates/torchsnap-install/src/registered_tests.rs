// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::ArchiveSource;
use torchsnap_gadget_services::gadget_source::test_helpers::archive_with_manifest;

#[test]
fn user_gadgets_carry_their_manifest_and_source_form() {
    let (_dir, archive) = archive_with_manifest("weather", "1.2.0", "");
    let source: Arc<dyn GadgetSource> =
        Arc::new(ArchiveSource::open(&archive).expect("archive opens"));
    let kinds = HashMap::from([
        (gid("weather"), GadgetSourceKind::User),
        (
            gid("app-torchsnap-clipboard-manager"),
            GadgetSourceKind::System,
        ),
        (gid("notes"), GadgetSourceKind::Dev),
    ]);
    let sources = HashMap::from([(gid("weather"), source)]);

    let registered = RegisteredGadgets::from_host(kinds, &sources);

    assert!(matches!(
        registered.get(&gid("weather")),
        Some(Registration::User { manifest, is_directory: false }) if manifest.gadget.version == "1.2.0"
    ));
    assert!(matches!(
        registered.get(&gid("app-torchsnap-clipboard-manager")),
        Some(Registration::System)
    ));
    assert!(matches!(
        registered.get(&gid("notes")),
        Some(Registration::Dev)
    ));
}

#[test]
fn user_gadget_without_a_loaded_source_is_left_out() {
    let kinds = HashMap::from([(gid("weather"), GadgetSourceKind::User)]);

    let registered = RegisteredGadgets::from_host(kinds, &HashMap::new());

    assert!(registered.get(&gid("weather")).is_none());
}

#[test]
fn the_bundled_names_are_kept_beside_the_registrations() {
    let names = vec![ProtectedName::new(
        Some(&gid("app-torchsnap-calculator")),
        "Calculator",
    )];
    let registered = RegisteredGadgets::default().with_bundled_names(names.clone());

    assert_eq!(registered.bundled_names(), names);
    assert!(registered.get(&gid("app-torchsnap-calculator")).is_none());
    assert!(RegisteredGadgets::default().bundled_names().is_empty());
}

#[test]
fn the_bundled_ids_are_kept_beside_the_registrations() {
    let registered = RegisteredGadgets::from_host(HashMap::new(), &HashMap::new())
        .with_bundled_ids(vec![gid("app-torchsnap-calculator")]);

    assert_eq!(registered.bundled_ids(), [gid("app-torchsnap-calculator")]);
    assert!(registered.get(&gid("app-torchsnap-calculator")).is_none());
    assert!(RegisteredGadgets::default().bundled_ids().is_empty());
}
