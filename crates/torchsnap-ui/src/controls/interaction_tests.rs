// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::{
    Button, Checkbox, FilterPill, SegmentOption, SegmentedControl, Select, Slider, Switch,
};
use crate::a11y::Accessible;
use crate::traits::Disableable;

/// The `Accessible` of each control that holds one, before and after
/// `disabled(true)`. `interactive` and the controls' own render paths
/// read the state from there.
fn states() -> Vec<(&'static str, Accessible, Accessible)> {
    let options = || vec![SegmentOption::new("tree", "Tree")];
    vec![
        (
            "button",
            Button::new("b", "Save").accessible().clone(),
            Button::new("b", "Save").disabled(true).accessible().clone(),
        ),
        (
            "checkbox",
            Checkbox::new("c", false, "Warnings").accessible().clone(),
            Checkbox::new("c", false, "Warnings")
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "filter pill",
            FilterPill::new("p", "Errors", false).accessible().clone(),
            FilterPill::new("p", "Errors", false)
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "segmented control",
            SegmentedControl::new("s", "View", options(), "tree")
                .accessible()
                .clone(),
            SegmentedControl::new("s", "View", options(), "tree")
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "select",
            Select::new("l", "Level", Vec::new(), None)
                .accessible()
                .clone(),
            Select::new("l", "Level", Vec::new(), None)
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "slider",
            Slider::new("v", 1.0, 0.0, 2.0, "Volume")
                .accessible()
                .clone(),
            Slider::new("v", 1.0, 0.0, 2.0, "Volume")
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "switch",
            Switch::new("w", false, "Enabled").accessible().clone(),
            Switch::new("w", false, "Enabled")
                .disabled(true)
                .accessible()
                .clone(),
        ),
    ]
}

#[test]
fn every_control_with_an_accessible_keeps_its_disabled_state_in_it() {
    for (name, enabled, disabled) in states() {
        assert!(!enabled.disabled, "{name} starts enabled");
        assert!(disabled.disabled, "{name} is disabled after disabled(true)");
        assert!(disabled.writes_node_flags(), "{name} writes its node flag");
        assert_eq!(
            Accessible {
                disabled: false,
                ..disabled
            },
            enabled,
            "{name} changes nothing else"
        );
    }
}
