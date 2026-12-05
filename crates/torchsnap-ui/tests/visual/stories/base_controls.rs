// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the base controls: one plain function per state. The sample
//! texts are demo content, not strings of the product.

use std::sync::Arc;

use gpui::{AnyElement, App, IntoElement, Window};

use super::Story;

use torchsnap_ui::controls::badge::{Badge, Tone};
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::controls::checkbox::Checkbox;
use torchsnap_ui::controls::confirm_button::ConfirmButton;
use torchsnap_ui::controls::copy_button::CopyButton;
use torchsnap_ui::controls::error_details::ErrorDetails;
use torchsnap_ui::controls::filter_pill::FilterPill;
use torchsnap_ui::controls::key_cap::KeyCap;
use torchsnap_ui::controls::progress_bar::ProgressBar;
use torchsnap_ui::controls::segmented_control::{SegmentOption, SegmentedControl};
use torchsnap_ui::controls::shortcut_keys::ShortcutKeys;
use torchsnap_ui::controls::switch::Switch;
use torchsnap_ui::controls::time_label::{Now, TimeLabel, TimeSource, TimeStyle};
use torchsnap_ui::icon::Icon;
use torchsnap_ui::prelude::*;

fn button_primary(_: &mut Window, _: &mut App) -> AnyElement {
    Button::new("story-button-primary", "Install")
        .variant(ButtonVariant::Primary)
        .into_any_element()
}

fn button_quiet(_: &mut Window, _: &mut App) -> AnyElement {
    Button::new("story-button-quiet", "Later").into_any_element()
}

fn button_destructive(_: &mut Window, _: &mut App) -> AnyElement {
    Button::new("story-button-destructive", "Delete")
        .variant(ButtonVariant::Destructive)
        .into_any_element()
}

fn button_outline(_: &mut Window, _: &mut App) -> AnyElement {
    Button::new("story-button-outline", "Choose file")
        .variant(ButtonVariant::Outline)
        .into_any_element()
}

fn button_small(_: &mut Window, _: &mut App) -> AnyElement {
    Button::new("story-button-small", "Retry")
        .variant(ButtonVariant::Primary)
        .small()
        .into_any_element()
}

fn button_icon(_: &mut Window, _: &mut App) -> AnyElement {
    Button::icon("story-button-icon", Icon::fallback().size(16.), "Settings")
        .variant(ButtonVariant::Outline)
        .into_any_element()
}

fn button_disabled(_: &mut Window, _: &mut App) -> AnyElement {
    Button::new("story-button-disabled", "Install")
        .variant(ButtonVariant::Primary)
        .disabled(true)
        .into_any_element()
}

fn confirm_button(_: &mut Window, _: &mut App) -> AnyElement {
    ConfirmButton::new("story-confirm", "Clear history", "Clear", "Cancel").into_any_element()
}

fn confirm_button_disabled(_: &mut Window, _: &mut App) -> AnyElement {
    ConfirmButton::new("story-confirm-disabled", "Clear history", "Clear", "Cancel")
        .disabled(true)
        .into_any_element()
}

fn copy_button(_: &mut Window, _: &mut App) -> AnyElement {
    CopyButton::new("story-copy", "ssh-ed25519 AAAA", "Copy", "Copied").into_any_element()
}

fn switch_off(_: &mut Window, _: &mut App) -> AnyElement {
    Switch::new("story-switch-off", false, "Launch at login").into_any_element()
}

fn button_focused(_: &mut Window, _: &mut App) -> AnyElement {
    // The ring is the accent colour, so a primary button's own fill would hide it.
    Button::new("story-button-focused", "Choose file")
        .variant(ButtonVariant::Outline)
        .into_any_element()
}

fn switch_focused(_: &mut Window, _: &mut App) -> AnyElement {
    Switch::new("story-switch-focused", false, "Launch at login").into_any_element()
}

fn checkbox_focused(_: &mut Window, _: &mut App) -> AnyElement {
    Checkbox::new("story-checkbox-focused", true, "Warnings").into_any_element()
}

fn switch_on(_: &mut Window, _: &mut App) -> AnyElement {
    Switch::new("story-switch-on", true, "Launch at login").into_any_element()
}

fn switch_disabled(_: &mut Window, _: &mut App) -> AnyElement {
    Switch::new("story-switch-disabled", true, "Launch at login")
        .disabled(true)
        .into_any_element()
}

fn checkbox_unchecked(_: &mut Window, _: &mut App) -> AnyElement {
    Checkbox::new("story-checkbox-off", false, "Warnings").into_any_element()
}

fn checkbox_checked(_: &mut Window, _: &mut App) -> AnyElement {
    Checkbox::new("story-checkbox-on", true, "Warnings").into_any_element()
}

fn checkbox_disabled(_: &mut Window, _: &mut App) -> AnyElement {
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

fn segmented_control(_: &mut Window, _: &mut App) -> AnyElement {
    SegmentedControl::new("story-segmented", "View", view_options(), "tree").into_any_element()
}

fn segmented_control_disabled(_: &mut Window, _: &mut App) -> AnyElement {
    SegmentedControl::new("story-segmented-disabled", "View", view_options(), "tree")
        .disabled(true)
        .into_any_element()
}

fn progress_bar_partial(_: &mut Window, _: &mut App) -> AnyElement {
    ProgressBar::new("story-progress", "Download")
        .fraction(0.4)
        .into_any_element()
}

fn progress_bar_pulsing(_: &mut Window, _: &mut App) -> AnyElement {
    ProgressBar::new("story-progress-pulsing", "Download")
        .pulsing()
        .into_any_element()
}

fn key_cap(_: &mut Window, _: &mut App) -> AnyElement {
    KeyCap::new("Esc").into_any_element()
}

fn shortcut_keys(_: &mut Window, _: &mut App) -> AnyElement {
    ShortcutKeys::new(["⌘", "⇧", "R"]).into_any_element()
}

fn badge_neutral(_: &mut Window, _: &mut App) -> AnyElement {
    Badge::new("gallery-badge-bundled", "Bundled").into_any_element()
}

fn badge_accent(_: &mut Window, _: &mut App) -> AnyElement {
    Badge::new("gallery-badge-local", "Local")
        .tone(Tone::Accent)
        .into_any_element()
}

fn badge_error(_: &mut Window, _: &mut App) -> AnyElement {
    Badge::new("gallery-badge-failed", "Failed")
        .tone(Tone::Error)
        .into_any_element()
}

fn badge_success(_: &mut Window, _: &mut App) -> AnyElement {
    Badge::new("gallery-badge-synced", "Synced")
        .tone(Tone::Success)
        .into_any_element()
}

fn badge_warning(_: &mut Window, _: &mut App) -> AnyElement {
    Badge::new("gallery-badge-stale", "Stale")
        .tone(Tone::Warning)
        .into_any_element()
}

/// A clock that stands still, so a story and its reference never change
/// with the time of day.
struct StoryClock;

impl TimeSource for StoryClock {
    fn now(&self) -> Now {
        Now {
            unix_seconds: STORY_NOW,
            utc_offset_seconds: 0,
        }
    }
}

/// 2023-11-14 22:13:20 UTC.
const STORY_NOW: i64 = 1_700_000_000;

fn time_label(
    id: &'static str,
    then: i64,
    style: TimeStyle,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    window
        .use_keyed_state(id, cx, |_, cx| {
            TimeLabel::new(id, then, style, Arc::new(StoryClock), cx)
        })
        .into_any_element()
}

fn time_label_relative(window: &mut Window, cx: &mut App) -> AnyElement {
    time_label(
        "story-time-relative",
        STORY_NOW - 5 * 60,
        TimeStyle::Relative,
        window,
        cx,
    )
}

fn time_label_date(window: &mut Window, cx: &mut App) -> AnyElement {
    time_label(
        "story-time-date",
        STORY_NOW - 5 * 86_400,
        TimeStyle::Date,
        window,
        cx,
    )
}

fn time_label_date_time(window: &mut Window, cx: &mut App) -> AnyElement {
    time_label(
        "story-time-date-time",
        STORY_NOW - 5 * 86_400,
        TimeStyle::DateTime,
        window,
        cx,
    )
}

fn badge_outlined_neutral(_: &mut Window, _: &mut App) -> AnyElement {
    Badge::new("gallery-tag-network", "Network")
        .outlined()
        .into_any_element()
}

fn badge_outlined_accent(_: &mut Window, _: &mut App) -> AnyElement {
    Badge::new("gallery-tag-broad", "Broad access")
        .outlined()
        .tone(Tone::Accent)
        .into_any_element()
}

fn badge_compact(_: &mut Window, cx: &mut App) -> AnyElement {
    let warning = torchsnap_ui::theme::palette(cx).warning;
    Badge::filled("gallery-tag-filled", "Broad access", warning).into_any_element()
}

fn error_details(_: &mut Window, _: &mut App) -> AnyElement {
    ErrorDetails::new(
        "story-error-details",
        "The update could not be downloaded.",
        "error: connection reset",
        "Copy details",
        "Copied",
    )
    .into_any_element()
}

fn filter_pill_off(_: &mut Window, _: &mut App) -> AnyElement {
    FilterPill::new("story-pill-off", "Errors", false)
        .count(12)
        .into_any_element()
}

fn filter_pill_on(_: &mut Window, _: &mut App) -> AnyElement {
    FilterPill::new("story-pill-on", "Errors", true)
        .count(12)
        .into_any_element()
}

fn filter_pill_disabled(_: &mut Window, _: &mut App) -> AnyElement {
    FilterPill::new("story-pill-disabled", "Errors", false)
        .disabled(true)
        .into_any_element()
}

/// Every story of this module, in page order.
pub const STORIES: &[Story] = &[
    Story::new("Button", "primary", button_primary),
    Story::new("Button", "quiet", button_quiet),
    Story::new("Button", "destructive", button_destructive),
    Story::new("Button", "outline", button_outline),
    Story::new("Button", "small", button_small),
    Story::new("Button", "icon", button_icon),
    Story::new("Button", "disabled", button_disabled),
    Story::new("Button", "keyboard focus", button_focused).focus_tab(1),
    Story::new("Confirm button", "default", confirm_button),
    Story::new("Confirm button", "disabled", confirm_button_disabled),
    Story::new("Copy button", "default", copy_button),
    Story::new("Switch", "off", switch_off),
    Story::new("Switch", "on", switch_on),
    Story::new("Switch", "disabled", switch_disabled),
    Story::new("Switch", "keyboard focus", switch_focused).focus_tab(1),
    Story::new("Checkbox", "unchecked", checkbox_unchecked),
    Story::new("Checkbox", "checked", checkbox_checked),
    Story::new("Checkbox", "disabled", checkbox_disabled),
    Story::new("Checkbox", "keyboard focus", checkbox_focused).focus_tab(1),
    Story::new("Segmented control", "default", segmented_control),
    Story::new("Segmented control", "disabled", segmented_control_disabled),
    Story::new("Progress bar", "partial", progress_bar_partial),
    Story::new("Progress bar", "pulsing", progress_bar_pulsing),
    Story::new("Key cap", "default", key_cap),
    Story::new("Shortcut keys", "default", shortcut_keys),
    Story::new("Badge", "neutral", badge_neutral),
    Story::new("Badge", "accent", badge_accent),
    Story::new("Badge", "error", badge_error),
    Story::new("Badge", "success", badge_success),
    Story::new("Badge", "warning", badge_warning),
    Story::new("Time label", "relative", time_label_relative),
    Story::new("Time label", "date", time_label_date),
    Story::new("Time label", "date and time", time_label_date_time),
    Story::new("Badge", "outlined neutral", badge_outlined_neutral),
    Story::new("Badge", "outlined accent", badge_outlined_accent),
    Story::new("Badge", "compact", badge_compact),
    Story::new("Error details", "default", error_details).sized(360.0, 140.0),
    Story::new("Filter pill", "off", filter_pill_off),
    Story::new("Filter pill", "on", filter_pill_on),
    Story::new("Filter pill", "disabled", filter_pill_disabled),
];
