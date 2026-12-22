// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_base::settings::memory::MemorySettings;
use torchsnap_gadget_manifest::test_support::gid;

#[test]
fn strips_the_enabled_key_and_the_gadget_prefix() {
    let settings = MemorySettings::with_keys(&[
        "enabled.foo",
        "enabled.foobar",
        "gadgets.foo.alpha",
        "gadgets.foo.nested.key",
        "appearance.theme",
    ]);

    strip_gadget_settings(&settings, &gid("foo")).expect("strip should succeed");

    assert_eq!(settings.keys(), vec!["appearance.theme", "enabled.foobar"]);
    assert_eq!(settings.save_count(), 1);
}

/// A gadget id that is a text prefix of another id must not take
/// the longer id's settings with it.
#[test]
fn keeps_the_keys_of_gadgets_whose_id_extends_the_stripped_one() {
    let settings = MemorySettings::with_keys(&[
        "enabled.calc",
        "enabled.app-torchsnap-calculator",
        "gadgets.calc.shortcut",
        "gadgets.app-torchsnap-calculator.history",
    ]);

    strip_gadget_settings(&settings, &gid("calc")).expect("strip should succeed");

    assert_eq!(
        settings.keys(),
        vec![
            "enabled.app-torchsnap-calculator",
            "gadgets.app-torchsnap-calculator.history"
        ]
    );
}

#[test]
fn saves_even_when_nothing_matched() {
    let settings = MemorySettings::with_keys(&["appearance.theme"]);

    strip_gadget_settings(&settings, &gid("foo")).expect("strip should succeed");

    assert_eq!(settings.keys(), vec!["appearance.theme"]);
    assert_eq!(settings.save_count(), 1);
}

#[test]
fn propagates_a_failed_save() {
    let settings = MemorySettings::with_keys(&["enabled.foo"]).failing_save();

    let error =
        strip_gadget_settings(&settings, &gid("foo")).expect_err("save failure must surface");

    assert!(format!("{error:#}").contains("disk full"));
}
