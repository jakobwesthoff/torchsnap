// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn gid(id: &str) -> GadgetId {
    GadgetId::new(id).expect("a valid id")
}

#[test]
fn the_keys_of_a_gadget_name_its_id() {
    let id = gid("calc");

    assert_eq!(enabled_key(&id), "enabled.calc");
    assert_eq!(gadget_key_prefix(&id), "gadgets.calc.");
    assert_eq!(gadget_setting_key(&id, "a.b"), "gadgets.calc.a.b");
}

#[test]
fn a_key_parses_into_its_id_and_kind() {
    assert_eq!(
        parse_gadget_key("enabled.calc"),
        Some(("calc", GadgetKey::Enabled))
    );
    assert_eq!(
        parse_gadget_key("gadgets.calc.a.b"),
        Some(("calc", GadgetKey::Setting("a.b")))
    );
}

#[test]
fn a_key_outside_both_namespaces_is_no_gadget_key() {
    for key in ["global_shortcut", "gadgets.calc", "enabled", "gadgets"] {
        assert_eq!(parse_gadget_key(key), None, "{key}");
    }
}

#[test]
fn only_the_switch_and_the_settings_of_the_gadget_are_its_keys() {
    let id = gid("calc");

    for key in ["enabled.calc", "gadgets.calc.precision", "gadgets.calc."] {
        assert!(is_key_of(key, &id), "{key}");
    }
    for key in [
        "enabled.calculator",
        "gadgets.calculator.precision",
        "gadgets.calc",
        "enabled.calc.x",
        "global_shortcut",
    ] {
        assert!(!is_key_of(key, &id), "{key}");
    }
}
