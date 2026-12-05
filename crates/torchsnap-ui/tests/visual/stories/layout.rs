// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the layout components. The sample texts are demo content,
//! not strings of the product.

use std::time::Duration;

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::{Story, sample_text};
use torchsnap_ui::controls::switch::Switch;
use torchsnap_ui::icon::Icon;
use torchsnap_ui::layout::banner::{Banner, BannerKind};
use torchsnap_ui::layout::card::Card;
use torchsnap_ui::layout::detail_pane::DetailPane;
use torchsnap_ui::layout::row::Row;
use torchsnap_ui::layout::row_note::RowNote;
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::layout::sidebar::{Sidebar, SidebarGroup, SidebarItem};
use torchsnap_ui::layout::split_pane::{SplitPane, SplitShare};
use torchsnap_ui::layout::stat_row::StatRow;
use torchsnap_ui::layout::window_chrome::WindowChrome;
use torchsnap_ui::loading::Loading;
use torchsnap_ui::prelude::*;

pub const STORIES: &[Story] = &[
    Story::new("Banner", "error", banner_error).sized(480.0, 96.0),
    Story::new("Banner", "info with action", banner_info).sized(480.0, 96.0),
    Story::new("Banner", "notice with dismiss", banner_notice).sized(480.0, 96.0),
    Story::new("Card", "empty", card_empty).sized(360.0, 160.0),
    Story::new("Card", "with rows", card_rows).sized(360.0, 200.0),
    Story::new("Row note", "refused value", row_note).sized(480.0, 80.0),
    Story::new("Section", "rows", section).sized(480.0, 200.0),
    Story::new("Row", "with description", row).sized(480.0, 120.0),
    Story::new("Row", "wrapping description", row_wrapping).sized(480.0, 140.0),
    Story::new("Row", "disabled", row_disabled).sized(480.0, 120.0),
    Story::new("Stat row", "default", stat_row).sized(360.0, 100.0),
    Story::new("Sidebar", "groups", sidebar).sized(240.0, 320.0),
    Story::new("Sidebar", "short window", sidebar_short).sized(240.0, 240.0),
    Story::new("Sidebar", "long names", sidebar_long_names).sized(240.0, 200.0),
    Story::new("Split pane", "two fifths", split_two_fifths).sized(680.0, 200.0),
    Story::new("Detail pane", "text", detail_pane_text).sized(420.0, 160.0),
    Story::new("Detail pane", "loading", detail_pane_loading).sized(420.0, 260.0),
    Story::new("Window chrome", "titled", window_chrome).sized(420.0, 200.0),
    Story::new("Window chrome", "untitled", window_chrome_untitled).sized(420.0, 200.0),
];

fn banner_error(_: &mut Window, _: &mut App) -> AnyElement {
    Banner::new(
        "story-banner-error",
        BannerKind::Error,
        "The gadget could not be loaded.",
    )
    .into_any_element()
}

fn banner_info(_: &mut Window, _: &mut App) -> AnyElement {
    Banner::new(
        "story-banner-info",
        BannerKind::Info,
        "A restart applies the new hotkey.",
    )
    .action("Restart", |_, _| {})
    .into_any_element()
}

fn banner_notice(_: &mut Window, _: &mut App) -> AnyElement {
    Banner::new(
        "story-banner-notice",
        BannerKind::Notice,
        "12 log lines were dropped.",
    )
    .dismiss("Dismiss", |_, _| {})
    .into_any_element()
}

fn card_empty(_: &mut Window, _: &mut App) -> AnyElement {
    Card::new("story-card-empty")
        .w(px(320.))
        .h(px(96.))
        .into_any_element()
}

fn card_rows(_: &mut Window, cx: &mut App) -> AnyElement {
    Card::new("story-card-rows")
        .w(px(320.))
        .child(sample_text("Floating surface", cx).p(px(16.)))
        .child(sample_text("Rows stay inside the corners", cx).p(px(16.)))
        .into_any_element()
}

fn row_note(_: &mut Window, cx: &mut App) -> AnyElement {
    let error = torchsnap_ui::theme::palette(cx).error;
    RowNote::new(
        "story-row-note",
        "The shortcut is taken by another app.",
        error,
    )
    .into_any_element()
}

fn section(_: &mut Window, _: &mut App) -> AnyElement {
    Section::new("story-section")
        .title("General")
        .child(
            Row::new("story-section-login", "Launch at login").control(Switch::new(
                "story-section-login-switch",
                true,
                "Launch at login",
            )),
        )
        .child(
            Row::new("story-section-updates", "Check for updates").control(Switch::new(
                "story-section-updates-switch",
                false,
                "Check for updates",
            )),
        )
        .into_any_element()
}

fn row(_: &mut Window, _: &mut App) -> AnyElement {
    Row::new("story-row", "Launch at login")
        .description("Starts Torchsnap when you log in.")
        .control(Switch::new("story-row-switch", true, "Launch at login"))
        .into_any_element()
}

fn row_wrapping(_: &mut Window, _: &mut App) -> AnyElement {
    Row::new("story-row-wrapping", "Check for updates automatically")
        .description(
            "Once a day, Torchsnap asks torchsnap.app for the newest version. \
             The request carries your IP address and nothing else about you.",
        )
        .control(Switch::new(
            "story-row-wrapping-switch",
            true,
            "Check for updates automatically",
        ))
        .into_any_element()
}

fn row_disabled(_: &mut Window, _: &mut App) -> AnyElement {
    Row::new("story-row-disabled", "Launch at login")
        .description("Managed by your organisation.")
        .control(Switch::new("story-row-disabled-switch", true, "Launch at login").disabled(true))
        .disabled(true)
        .into_any_element()
}

fn stat_row(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(StatRow::new("gallery-stat-gadgets", "Gadgets", "14"))
        .child(StatRow::new("gallery-stat-memory", "Memory", "182.4 MB"))
        .into_any_element()
}

fn sidebar(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .h(px(280.))
        .child(
            Sidebar::new("story-sidebar")
                .group(
                    SidebarGroup::new()
                        .item(
                            SidebarItem::new("story-sidebar-general", "General")
                                .icon(Icon::fallback().size(16.))
                                .selected(true),
                        )
                        .item(
                            SidebarItem::new("story-sidebar-hotkeys", "Hotkeys")
                                .icon(Icon::fallback().size(16.)),
                        ),
                )
                .group(
                    SidebarGroup::new()
                        .title("Gadgets")
                        .item(SidebarItem::new("story-sidebar-calculator", "Calculator"))
                        .item(SidebarItem::new("story-sidebar-notes", "Notes")),
                ),
        )
        .into_any_element()
}

/// More entries than the 200 pt window shows: the last ones are below the
/// fold and the scrollbar says so.
fn sidebar_short(_: &mut Window, _: &mut App) -> AnyElement {
    let gadgets = [
        "Calculator",
        "Clipboard",
        "Emoji Picker",
        "Notes",
        "Timer",
        "Weather",
    ];
    div()
        .h(px(200.))
        .child(
            Sidebar::new("story-sidebar-short")
                .group(
                    SidebarGroup::new()
                        .item(SidebarItem::new("story-short-general", "General").selected(true))
                        .item(SidebarItem::new("story-short-gadgets", "Gadgets")),
                )
                .group(gadgets.iter().enumerate().fold(
                    SidebarGroup::new().title("Gadgets"),
                    |group, (index, name)| {
                        group.item(SidebarItem::new(("story-short-gadget", index), *name))
                    },
                ))
                .into_any_element(),
        )
        .into_any_element()
}

/// Gadget names wider than an entry: cut to one line with an ellipsis,
/// with and without an icon.
fn sidebar_long_names(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .h(px(160.))
        .child(
            Sidebar::new("story-sidebar-long")
                .group(
                    SidebarGroup::new()
                        .item(
                            SidebarItem::new(
                                "story-long-icon",
                                "Quarterly Revenue Dashboard for the Whole Company",
                            )
                            .icon(Icon::fallback().size(16.))
                            .selected(true),
                        )
                        .item(SidebarItem::new("story-long-plain", "Short"))
                        .item(SidebarItem::new(
                            "story-long-name",
                            "A Gadget Whose Author Gave It a Name That Goes On and On",
                        )),
                )
                .into_any_element(),
        )
        .into_any_element()
}

fn window_chrome(_: &mut Window, cx: &mut App) -> AnyElement {
    div()
        .h(px(168.))
        .child(
            WindowChrome::new()
                .title("Torchsnap")
                .child(sample_text("Window content", cx).p(px(16.))),
        )
        .into_any_element()
}

fn window_chrome_untitled(_: &mut Window, cx: &mut App) -> AnyElement {
    div()
        .h(px(168.))
        .child(WindowChrome::new().child(sample_text("Window content", cx).p(px(16.))))
        .into_any_element()
}

fn split_two_fifths(_: &mut Window, cx: &mut App) -> AnyElement {
    let list = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .child(sample_text("Meeting notes", cx))
        .child(sample_text("https://example.com", cx))
        .child(sample_text("Screenshot", cx));
    let detail = div()
        .p(px(12.))
        .child(sample_text("The detail of the selected entry.", cx));
    div()
        .h(px(160.))
        .child(SplitPane::new(
            "story-split",
            SplitShare::TwoFifths,
            list,
            detail,
        ))
        .into_any_element()
}

fn detail_pane(window: &mut Window, cx: &mut App, loading: bool) -> AnyElement {
    let scroll = window
        .use_keyed_state("story-detail-scroll", cx, |_, _| gpui::ScrollHandle::new())
        .read(cx)
        .clone();
    let focus = window
        .use_keyed_state("story-detail-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let content = if loading {
        // Past the debounce, so the story shows the state.
        div()
            .size_full()
            .p(px(12.))
            .child(Loading::ghost("story-detail-loading").elapsed(Duration::from_millis(750)))
    } else {
        div()
            .p(px(12.))
            .child(sample_text("Copied an hour ago from the notes app.", cx))
    };
    div()
        .h(px(if loading { 220. } else { 128. }))
        .child(DetailPane::new("story-detail", "Detail", &focus, &scroll).child(content))
        .into_any_element()
}

fn detail_pane_text(window: &mut Window, cx: &mut App) -> AnyElement {
    detail_pane(window, cx, false)
}

fn detail_pane_loading(window: &mut Window, cx: &mut App) -> AnyElement {
    detail_pane(window, cx, true)
}
