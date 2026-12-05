// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the base controls: one plain function per state, each
//! returning the element a gallery page and a visual test draw. The
//! sample texts are demo content, not strings of the product.

use gpui::{AnyElement, IntoElement};

use crate::controls::badge::{Badge, Tone};
use crate::controls::button::{Button, ButtonSize, ButtonVariant};
use crate::controls::checkbox::Checkbox;
use crate::controls::confirm_button::ConfirmButton;
use crate::controls::copy_button::CopyButton;
use crate::controls::filter_pill::FilterPill;
use crate::controls::key_cap::KeyCap;
use crate::controls::progress_bar::ProgressBar;
use crate::controls::segmented_control::{SegmentOption, SegmentedControl};
use crate::controls::shortcut_keys::ShortcutKeys;
use crate::controls::switch::Switch;
use crate::controls::tag::Tag;
use crate::icon::Icon;

pub fn button_primary() -> AnyElement {
    Button::new("story-button-primary", "Install")
        .variant(ButtonVariant::Primary)
        .into_any_element()
}

pub fn button_quiet() -> AnyElement {
    Button::new("story-button-quiet", "Later").into_any_element()
}

pub fn button_destructive() -> AnyElement {
    Button::new("story-button-destructive", "Delete")
        .variant(ButtonVariant::Destructive)
        .into_any_element()
}

pub fn button_outline() -> AnyElement {
    Button::new("story-button-outline", "Choose file")
        .variant(ButtonVariant::Outline)
        .into_any_element()
}

pub fn button_small() -> AnyElement {
    Button::new("story-button-small", "Retry")
        .variant(ButtonVariant::Primary)
        .size(ButtonSize::Small)
        .into_any_element()
}

pub fn button_icon() -> AnyElement {
    Button::icon("story-button-icon", Icon::fallback().size(16.), "Settings")
        .variant(ButtonVariant::Outline)
        .into_any_element()
}

pub fn button_disabled() -> AnyElement {
    Button::new("story-button-disabled", "Install")
        .variant(ButtonVariant::Primary)
        .disabled(true)
        .into_any_element()
}

pub fn confirm_button() -> AnyElement {
    ConfirmButton::new("story-confirm", "Clear history", "Clear", "Cancel").into_any_element()
}

pub fn confirm_button_disabled() -> AnyElement {
    ConfirmButton::new("story-confirm-disabled", "Clear history", "Clear", "Cancel")
        .disabled(true)
        .into_any_element()
}

pub fn copy_button() -> AnyElement {
    CopyButton::new("story-copy", "ssh-ed25519 AAAA", "Copy", "Copied").into_any_element()
}

pub fn switch_off() -> AnyElement {
    Switch::new("story-switch-off", false, "Launch at login").into_any_element()
}

pub fn switch_on() -> AnyElement {
    Switch::new("story-switch-on", true, "Launch at login").into_any_element()
}

pub fn switch_disabled() -> AnyElement {
    Switch::new("story-switch-disabled", true, "Launch at login")
        .disabled(true)
        .into_any_element()
}

pub fn checkbox_unchecked() -> AnyElement {
    Checkbox::new("story-checkbox-off", false, "Warnings").into_any_element()
}

pub fn checkbox_checked() -> AnyElement {
    Checkbox::new("story-checkbox-on", true, "Warnings").into_any_element()
}

pub fn checkbox_disabled() -> AnyElement {
    Checkbox::new("story-checkbox-disabled", true, "Warnings")
        .disabled(true)
        .into_any_element()
}

fn view_options() -> Vec<SegmentOption> {
    vec![
        SegmentOption::new("list", "List"),
        SegmentOption::new("tree", "Tree"),
        SegmentOption::new("raw", "Raw"),
    ]
}

pub fn segmented_control() -> AnyElement {
    SegmentedControl::new("story-segmented", "View", view_options(), "tree").into_any_element()
}

pub fn segmented_control_disabled() -> AnyElement {
    SegmentedControl::new("story-segmented-disabled", "View", view_options(), "tree")
        .disabled(true)
        .into_any_element()
}

pub fn progress_bar_partial() -> AnyElement {
    ProgressBar::new("story-progress", "Download")
        .fraction(0.4)
        .into_any_element()
}

pub fn progress_bar_pulsing() -> AnyElement {
    ProgressBar::new("story-progress-pulsing", "Download")
        .pulsing()
        .into_any_element()
}

pub fn key_cap() -> AnyElement {
    KeyCap::new("Esc").into_any_element()
}

pub fn shortcut_keys() -> AnyElement {
    ShortcutKeys::new(["⌘", "⇧", "R"]).into_any_element()
}

pub fn badge_neutral() -> AnyElement {
    Badge::new("Bundled").into_any_element()
}

pub fn badge_accent() -> AnyElement {
    Badge::new("Local").tone(Tone::Accent).into_any_element()
}

pub fn badge_error() -> AnyElement {
    Badge::new("Failed").tone(Tone::Error).into_any_element()
}

pub fn tag_neutral() -> AnyElement {
    Tag::new("Network").into_any_element()
}

pub fn tag_accent() -> AnyElement {
    Tag::new("Broad access")
        .tone(Tone::Accent)
        .into_any_element()
}

pub fn filter_pill_off() -> AnyElement {
    FilterPill::new("story-pill-off", "Errors", false)
        .count(12)
        .into_any_element()
}

pub fn filter_pill_on() -> AnyElement {
    FilterPill::new("story-pill-on", "Errors", true)
        .count(12)
        .into_any_element()
}

pub fn filter_pill_disabled() -> AnyElement {
    FilterPill::new("story-pill-disabled", "Errors", false)
        .disabled(true)
        .into_any_element()
}

/// A story: a plain function that returns its element.
pub type Story = fn() -> AnyElement;

/// Every story of this module, named, in page order.
pub fn all() -> Vec<(&'static str, Story)> {
    vec![
        ("button primary", button_primary),
        ("button quiet", button_quiet),
        ("button destructive", button_destructive),
        ("button outline", button_outline),
        ("button small", button_small),
        ("button icon", button_icon),
        ("button disabled", button_disabled),
        ("confirm button", confirm_button),
        ("confirm button disabled", confirm_button_disabled),
        ("copy button", copy_button),
        ("switch off", switch_off),
        ("switch on", switch_on),
        ("switch disabled", switch_disabled),
        ("checkbox unchecked", checkbox_unchecked),
        ("checkbox checked", checkbox_checked),
        ("checkbox disabled", checkbox_disabled),
        ("segmented control", segmented_control),
        ("segmented control disabled", segmented_control_disabled),
        ("progress bar partial", progress_bar_partial),
        ("progress bar pulsing", progress_bar_pulsing),
        ("key cap", key_cap),
        ("shortcut keys", shortcut_keys),
        ("badge neutral", badge_neutral),
        ("badge accent", badge_accent),
        ("badge error", badge_error),
        ("tag neutral", tag_neutral),
        ("tag accent", tag_accent),
        ("filter pill off", filter_pill_off),
        ("filter pill on", filter_pill_on),
        ("filter pill disabled", filter_pill_disabled),
    ]
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::test_support::laid_out_height;

    #[gpui::test]
    fn every_story_draws_something(cx: &mut TestAppContext) {
        for (name, story) in all() {
            let height = laid_out_height(cx, story);
            assert!(height > 0.0, "{name} has no height");
        }
    }
}
