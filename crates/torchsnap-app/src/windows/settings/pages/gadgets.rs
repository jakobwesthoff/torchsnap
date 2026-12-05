// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Gadgets page: every gadget Settings lists, with its switch, what
//! it may do and what waits for a restart.
//!
//! A row is a gadget the host loaded, joined with the install model's
//! pending change for it. A gadget installed since start has no loaded
//! form yet and gets a row of its own, so the list shows it before the
//! restart that loads it.
//!
//! TODO: S6 adds the install area (file picker and drop zone) and the
//! restart prompt above the list.

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Context, ElementId, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Text, Window, div, px,
};
use serde_json::json;
use torchsnap_core::gadget_install::PendingGadget;
use torchsnap_core::gadget_install::pending::PendingKind;
use torchsnap_core::gadget_install::permission_groups::{
    PermissionGroup, Platform, group_permissions,
};
use torchsnap_core::gadget_install::review::{PermissionItem, declared_permission_items};
use torchsnap_core::wasm::source::GadgetSourceKind;
use torchsnap_ui::a11y_text;
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::controls::badge::{Badge, Tone};
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::controls::disclosure::Disclosure;
use torchsnap_ui::controls::switch::Switch;
use torchsnap_ui::layout::banner::{Banner, BannerKind};
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::overlay::tooltip::{Tooltip, TooltipButton};
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use crate::app_state;
use crate::install;
use crate::models::gadgets::{
    GadgetsModel, crash_banner_text, load_failure_text, problem_banner_text,
};
use crate::models::install::InstallModel;
use crate::models::settings::SettingsModel;
use crate::ports::gadgets::{GadgetDescription, GadgetIconRef};
use crate::shared::gadget_icon::gadget_icon;
use crate::windows::settings::install as install_ui;
use crate::windows::settings::routes::heading;
use crate::windows::settings::{Settings, gadgets_model};

/// The width of the slot after the switch. It is fixed so every switch
/// sits in one column whatever the slot holds.
const TRAILING_WIDTH: f32 = 112.0;

/// The icon tile's side and the icon inside it.
const TILE: f32 = 32.0;
const TILE_ICON: f32 = 20.0;

/// How much of a row is left while its gadget is not running or will not
/// run after the restart.
const DIMMED: f32 = 0.6;

// =========================================================
// Row data
// =========================================================

/// What the page shows of one gadget.
#[derive(Debug, Clone)]
struct GadgetRow {
    id: String,
    name: String,
    description: String,
    icon: GadgetIconRef,
    source: GadgetSourceKind,
    /// The version that runs. `None` for native gadgets and for a gadget
    /// that is not loaded yet.
    version: Option<String>,
    permissions: Vec<PermissionItem>,
    /// False for a gadget that exists only as a change waiting for a
    /// restart.
    loaded: bool,
    change: Option<PendingGadget>,
}

/// The rows: loaded gadgets in the host's order, then the installs of
/// this session that load after the restart, by name.
fn rows(gadgets: &[GadgetDescription], pending: &HashMap<String, PendingGadget>) -> Vec<GadgetRow> {
    let mut rows: Vec<GadgetRow> = gadgets
        .iter()
        .map(|gadget| GadgetRow {
            id: gadget.id.clone(),
            name: gadget.name.clone(),
            description: gadget.description.clone(),
            icon: gadget.icon.clone(),
            source: gadget.source,
            version: gadget.version.clone(),
            permissions: declared_permission_items(
                gadget.permissions.as_ref(),
                gadget.database_bytes,
            ),
            loaded: true,
            change: pending.get(&gadget.id).cloned(),
        })
        .collect();

    let mut waiting: Vec<GadgetRow> = pending
        .iter()
        .filter(|(id, _)| !gadgets.iter().any(|gadget| &gadget.id == *id))
        .map(|(id, change)| GadgetRow {
            id: id.clone(),
            name: change.name.clone(),
            description: change.description.clone(),
            icon: GadgetIconRef::Iconify("heroicons:puzzle-piece"),
            source: GadgetSourceKind::User,
            version: None,
            permissions: Vec::new(),
            loaded: false,
            change: Some(change.clone()),
        })
        .collect();
    waiting.sort_by_key(|row| (row.name.to_lowercase(), row.id.clone()));
    rows.extend(waiting);
    rows
}

/// The version after the name: the running one, or `old → new` while a
/// change waits.
fn version_text(row: &GadgetRow) -> Option<String> {
    let Some(change) = &row.change else {
        return row.version.clone();
    };
    if change.kind == PendingKind::Uninstalled {
        return change.previous_version.clone();
    }
    match (&change.previous_version, &change.version) {
        (Some(previous), Some(next)) => Some(format!("{previous} → {next}")),
        (_, next) => next.clone(),
    }
}

fn pending_text(change: &PendingGadget) -> String {
    let version = change.version.as_deref().unwrap_or_default();
    match change.kind {
        PendingKind::Installed => "Installs on restart".to_owned(),
        PendingKind::Replaced => format!("Updates to {version} on restart"),
        PendingKind::Reinstalled => format!("Reinstalls {version} on restart"),
        PendingKind::Uninstalled => "Removed on restart".to_owned(),
    }
}

/// A gadget that is not running yet, or will not run after the restart,
/// is dimmed. A replaced one keeps running until then.
fn is_dimmed(row: &GadgetRow) -> bool {
    row.change
        .as_ref()
        .is_some_and(|change| change.kind != PendingKind::Replaced)
}

/// The switch of a gadget cannot be used before the restart that
/// installs or removes it, and nor can a start be retried.
fn is_switch_disabled(row: &GadgetRow) -> bool {
    switch_disabled(row.loaded, row.change.as_ref())
}

/// The rule behind [`is_switch_disabled`], shared with the page of a
/// single gadget: the switch is off limits while the gadget is not
/// loaded or is removed on restart.
pub(super) fn switch_disabled(loaded: bool, change: Option<&PendingGadget>) -> bool {
    !loaded || change.is_some_and(|change| change.kind == PendingKind::Uninstalled)
}

/// What fills the slot after the switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trailing {
    /// Takes back the change that waits for a restart.
    Undo,
    Uninstall,
    /// Says why the gadget cannot be uninstalled.
    Badge(GadgetSourceKind),
}

fn trailing(row: &GadgetRow) -> Trailing {
    if row.change.is_some() {
        Trailing::Undo
    } else if row.source == GadgetSourceKind::User {
        Trailing::Uninstall
    } else {
        Trailing::Badge(row.source)
    }
}

/// The text and tooltip of a source badge.
fn badge_text(kind: GadgetSourceKind) -> (&'static str, &'static str) {
    match kind {
        GadgetSourceKind::Builtin => (
            "Built-in",
            "Native gadget compiled into the app. Always present.",
        ),
        GadgetSourceKind::System => (
            "Bundled",
            "Bundled with the app. Updated with Torchsnap; cannot be uninstalled.",
        ),
        GadgetSourceKind::User => ("User", "WASM gadget you installed. Uninstall available."),
        GadgetSourceKind::Dev => (
            "Dev",
            "WASM gadget loaded from the repository in debug builds. Release builds never include it.",
        ),
    }
}

/// What the line under a gadget says about its permissions.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PermissionSummary {
    /// Native gadgets are code of the app: there is no manifest to list.
    NotListed,
    None,
    Groups {
        titles: Vec<&'static str>,
        broad: bool,
    },
}

fn permission_summary(source: GadgetSourceKind, groups: &[PermissionGroup]) -> PermissionSummary {
    if source == GadgetSourceKind::Builtin {
        return PermissionSummary::NotListed;
    }
    if groups.is_empty() {
        return PermissionSummary::None;
    }
    PermissionSummary::Groups {
        titles: groups.iter().map(|group| group.title).collect(),
        broad: groups.iter().any(|group| group.broad),
    }
}

// =========================================================
// The page
// =========================================================

/// The page of the Gadgets destination.
pub fn render(window: &mut Window, cx: &mut Context<Settings>) -> AnyElement {
    let palette = theme::palette(cx);
    let gadgets = gadgets_model(cx);
    let settings = app_state::models(cx).settings;
    let installs = install::try_model(cx);

    let pending = installs
        .as_ref()
        .map(|installs| installs.read(cx).pending().clone())
        .unwrap_or_default();
    let rows = rows(gadgets.read(cx).gadgets(), &pending);

    let list = if rows.is_empty() {
        div()
            .px(px(4.))
            .text_size(px(14.))
            .text_color(palette.text_muted)
            .child(empty_text())
            .into_any_element()
    } else {
        let assets = HeroIconAssets::new();
        let mut section = Section::new("gadgets-list").title("Installed gadgets");
        for row in &rows {
            section = section.child(render_row(
                row,
                &assets,
                &gadgets,
                &settings,
                installs.as_ref(),
                window.scale_factor(),
                cx,
            ));
        }
        section.into_any_element()
    };

    let error = installs
        .as_ref()
        .and_then(|installs| installs.read(cx).error().cloned())
        .map(|error| {
            let installs = installs.clone();
            let message = error.message;
            Banner::new("install-error", BannerKind::Error, message).dismiss(
                "Dismiss",
                move |_, cx| {
                    if let Some(installs) = &installs {
                        installs.update(cx, |model, cx| model.dismiss_error(cx));
                    }
                },
            )
        });

    // A skipped gadget has no row: the host never registered it. Its
    // banner carries the Uninstall of an archive in the gadgets directory,
    // unless a loaded gadget has the same id or a change for the id waits;
    // the waiting change shows as a row.
    let not_loaded: Vec<AnyElement> = {
        let loaded = gadgets.read(cx).gadgets();
        gadgets
            .read(cx)
            .load_failures()
            .iter()
            .enumerate()
            .filter_map(|(index, failure)| {
                let uninstallable =
                    installs
                        .as_ref()
                        .zip(failure.path.as_ref())
                        .and_then(|(installs, path)| {
                            let id = installs.read(cx).unloaded_gadget_id(path)?;
                            Some((installs.clone(), path.clone(), id))
                        });
                if let Some((_, _, id)) = &uninstallable
                    && pending.contains_key(id)
                {
                    return None;
                }
                let mut banner = Banner::new(
                    SharedString::from(format!("load-failure-{index}")),
                    BannerKind::Error,
                    load_failure_text(failure),
                );
                if let Some((installs, path, id)) = uninstallable
                    && !loaded.iter().any(|gadget| gadget.id == id)
                    && !installs.read(cx).is_uninstalling_unloaded(&path)
                {
                    banner = banner.selector("load-failure-uninstall").action(
                        "Uninstall",
                        move |_, cx| {
                            installs.update(cx, |model, cx| model.uninstall_unloaded(&path, cx));
                        },
                    );
                }
                Some(
                    div()
                        .debug_selector(move || format!("gadget-load-failure-{index}"))
                        .child(banner)
                        .into_any_element(),
                )
            })
            .collect()
    };

    let restart = installs
        .as_ref()
        .and_then(|installs| install_ui::restart_bar(installs, cx));
    let drop_zone = installs
        .as_ref()
        .map(|installs| install_ui::drop_area(installs, cx));

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(heading("page-title-Gadgets", "Gadgets", cx))
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(palette.text_muted)
                        .child(a11y_text::text(
                            &ElementId::from("gadgets-page"),
                            "description",
                            "Enable, disable, install and uninstall gadgets. Built-in and \
                             bundled gadgets ship with the app and cannot be removed.",
                        )),
                ),
        )
        .children(restart)
        .children(error)
        .children(not_loaded)
        .children(drop_zone)
        .child(list)
        .into_any_element()
}

/// The line shown while no gadget is registered.
fn empty_text() -> Text {
    a11y_text::text(
        &ElementId::from("gadgets-page"),
        "empty",
        "No gadgets registered.",
    )
}

/// A string of the gadget row `row_id`, as a text node. The gadget id keeps
/// the node unique among the rows of the list.
fn row_text(row_id: &str, part: impl Into<SharedString>, string: impl Into<SharedString>) -> Text {
    a11y_text::text(
        &ElementId::from(SharedString::from(format!("gadget-text-{row_id}"))),
        part,
        string,
    )
}

fn render_row(
    row: &GadgetRow,
    assets: &HeroIconAssets,
    gadgets: &Entity<GadgetsModel>,
    settings: &Entity<SettingsModel>,
    installs: Option<&Entity<InstallModel>>,
    scale: f32,
    cx: &mut App,
) -> AnyElement {
    let palette = theme::palette(cx);
    let enabled = gadgets.read(cx).is_enabled(&row.id, cx);
    let dimmed = is_dimmed(row);
    let dim = if dimmed { DIMMED } else { 1.0 };
    let switch_disabled = is_switch_disabled(row);

    let tile = div()
        .flex_none()
        .size(px(TILE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .bg(palette.surface_hover)
        .opacity(dim)
        .child(gadget_icon(
            assets, gadgets, &row.id, &row.icon, TILE_ICON, scale, cx,
        ));

    let name_line = div()
        .flex()
        .items_baseline()
        .gap(px(6.))
        .child(
            div()
                .truncate()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text_primary)
                .child(row_text(&row.id, "name", row.name.clone())),
        )
        .children(version_text(row).map(|version| {
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .child(row_text(&row.id, "version", version))
        }));

    // The text dims, but the column does not: it holds the permissions
    // disclosure, and a faded control draws a faded focus ring.
    let mut text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(name_line.opacity(dim))
        .child(
            div()
                .truncate()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.text_muted)
                .opacity(dim)
                .child(row_text(&row.id, "description", row.description.clone())),
        );
    if let Some(change) = &row.change {
        text = text.child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.accent)
                .opacity(dim)
                .child(row_text(&row.id, "change", pending_text(change))),
        );
    }
    if row.loaded {
        text = text.child(permission_line(row, cx));
    }

    let switch = {
        let key = format!("enabled.{}", row.id);
        let settings = settings.clone();
        div()
            .flex_none()
            .debug_selector({
                let id = row.id.clone();
                move || format!("gadget-switch-{id}")
            })
            .child(
                Switch::new(
                    SharedString::from(format!("gadget-enabled-{}", row.id)),
                    enabled,
                    format!("Enable {}", row.name),
                )
                .disabled(switch_disabled)
                .on_change(move |value, _, cx| {
                    settings.update(cx, |settings, cx| {
                        settings.set_raw(&key, json!(*value), cx);
                    });
                }),
            )
    };

    let head = div()
        .flex()
        .items_start()
        .gap(px(12.))
        .child(text)
        .child(switch)
        .child(
            div()
                .flex_none()
                .w(px(TRAILING_WIDTH))
                .flex()
                .justify_end()
                .child(trailing_control(row, installs)),
        );

    let mut column = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(8.))
        .child(head);
    if row.loaded && enabled {
        column = column.children(failure_card(row, gadgets, !switch_disabled, dim, cx));
        column = column.children(problem_card(row, gadgets, dim, cx));
    } else if row.loaded {
        column = column.children(crash_card(row, gadgets, dim, cx));
    }
    if row.loaded {
        column = column.children(host_note_cards(row, gadgets, dim, cx));
    }

    div()
        .id(SharedString::from(format!("gadget-row-{}", row.id)))
        .flex()
        .flex_none()
        .items_start()
        .gap(px(12.))
        .px(px(16.))
        .py(px(12.))
        .child(tile)
        .child(column)
        .into_any_element()
}

/// Undo, Uninstall or the source badge.
fn trailing_control(row: &GadgetRow, installs: Option<&Entity<InstallModel>>) -> AnyElement {
    let id = row.id.clone();
    let name = &row.name;
    match trailing(row) {
        Trailing::Undo => {
            let installs = installs.cloned();
            div()
                .debug_selector({
                    let id = id.clone();
                    move || format!("gadget-undo-{id}")
                })
                .child(TooltipButton::new(
                    SharedString::from(format!("undo-tip-{id}")),
                    "Undo this change before it takes effect",
                    Button::new(SharedString::from(format!("undo-{id}")), "Undo")
                        .aria_label(format!("Undo the change to {name}"))
                        .variant(ButtonVariant::Outline)
                        .small()
                        .on_click(move |_, cx| {
                            if let Some(installs) = &installs {
                                installs.update(cx, |model, cx| model.undo(&id, cx));
                            }
                        }),
                ))
                .into_any_element()
        }
        Trailing::Uninstall => {
            let installs = installs.cloned();
            div()
                .debug_selector({
                    let id = id.clone();
                    move || format!("gadget-uninstall-{id}")
                })
                .child(TooltipButton::new(
                    SharedString::from(format!("uninstall-tip-{id}")),
                    "Uninstall this user gadget",
                    Button::new(SharedString::from(format!("uninstall-{id}")), "Uninstall")
                        .aria_label(format!("Uninstall {name}"))
                        .variant(ButtonVariant::Quiet)
                        .small()
                        .on_click(move |_, cx| {
                            if let Some(installs) = &installs {
                                installs.update(cx, |model, cx| model.uninstall(&id, cx));
                            }
                        }),
                ))
                .into_any_element()
        }
        Trailing::Badge(kind) => {
            let (label, tooltip) = badge_text(kind);
            div()
                .id(SharedString::from(format!("badge-{id}")))
                .tooltip(Tooltip::text(tooltip))
                .child(
                    Badge::new(SharedString::from(format!("badge-label-{id}")), label)
                        .tone(match kind {
                            GadgetSourceKind::User => Tone::Accent,
                            _ => Tone::Neutral,
                        })
                        .described(tooltip),
                )
                .into_any_element()
        }
    }
}

/// The quiet line under a gadget that opens into its grouped
/// permissions.
fn permission_line(row: &GadgetRow, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let groups = group_permissions(&row.permissions, &[], Platform::current());
    let quiet = |text: &'static str| {
        div()
            .mt(px(4.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(palette.text_muted)
            .child(row_text(&row.id, "permissions", text))
            .into_any_element()
    };
    match permission_summary(row.source, &groups) {
        PermissionSummary::NotListed => quiet("Permissions aren't listed for built-in gadgets"),
        PermissionSummary::None => quiet("No permissions"),
        PermissionSummary::Groups { titles, broad } => {
            let mut label = titles.join(" · ");
            if broad {
                label.push_str(" · broad access");
            }
            Disclosure::new(SharedString::from(format!("permissions-{}", row.id)), label)
                .child(permission_list(&row.id, &groups, cx))
                .into_any_element()
        }
    }
}

/// The grants of each group, one line each, with the lines of a grant
/// (folder, variables, limits) under it.
fn permission_list(row_id: &str, groups: &[PermissionGroup], cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let mut list = div().flex().flex_col().gap(px(8.)).pl(px(16.)).pb(px(4.));
    for (group_index, group) in groups.iter().enumerate() {
        let mut block = div().flex().flex_col().child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text_secondary)
                .child(row_text(
                    row_id,
                    format!("group-{group_index}"),
                    group.title,
                )),
        );
        for (entry_index, entry) in group.entries.iter().enumerate() {
            block = block.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(palette.text_muted)
                    .child(row_text(
                        row_id,
                        format!("group-{group_index}-entry-{entry_index}"),
                        entry.text.clone(),
                    )),
            );
            for (line_index, line) in entry.lines.iter().enumerate() {
                let selector = format!(
                    "gadget-permission-line-{row_id}-{group_index}-{entry_index}-{line_index}"
                );
                block = block.child(
                    div()
                        .pl(px(12.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(palette.text_muted)
                        .debug_selector(move || selector.clone())
                        .child(row_text(
                            row_id,
                            format!("group-{group_index}-entry-{entry_index}-line-{line_index}"),
                            line.text.clone(),
                        )),
                );
            }
        }
        list = list.child(block);
    }
    list.into_any_element()
}

/// The card under a row whose gadget failed to start, with Retry. While
/// the retry runs it says so and offers nothing. A gadget that cannot be
/// switched has no start to retry, so its card has no button.
fn failure_card(
    row: &GadgetRow,
    gadgets: &Entity<GadgetsModel>,
    retry_allowed: bool,
    opacity: f32,
    cx: &App,
) -> Option<AnyElement> {
    let model = gadgets.read(cx);
    let reason = model.enable_failure(&row.id)?;
    let banner = if model.is_retrying(&row.id) {
        Banner::new(
            SharedString::from(format!("start-failure-{}", row.id)),
            BannerKind::Notice,
            format!("Retrying {}...", row.name),
        )
    } else {
        let banner = Banner::new(
            SharedString::from(format!("start-failure-{}", row.id)),
            BannerKind::Error,
            format!("{} failed to start: {reason}", row.name),
        );
        if retry_allowed {
            let gadgets = gadgets.clone();
            let id = row.id.clone();
            banner.action("Retry", move |_, cx| {
                gadgets.update(cx, |model, cx| model.retry_enable(&id, cx));
            })
        } else {
            banner
        }
    };
    Some(banner.dimmed(opacity).into_any_element())
}

/// The card under a row whose gadget crashed and was turned off. It has
/// no button: the switch above starts the gadget again.
fn crash_card(
    row: &GadgetRow,
    gadgets: &Entity<GadgetsModel>,
    opacity: f32,
    cx: &App,
) -> Option<AnyElement> {
    gadgets.read(cx).crash(&row.id)?;
    let banner = Banner::new(
        SharedString::from(format!("crash-{}", row.id)),
        BannerKind::Error,
        crash_banner_text(&row.name),
    );
    let id = row.id.clone();
    Some(
        div()
            .debug_selector(move || format!("crash-{id}"))
            .opacity(opacity)
            .child(banner)
            .into_any_element(),
    )
}

/// The card under a row whose running gadget reported a problem. Like the
/// crash card it has no button: the gadget keeps running, and the switch
/// restarts it.
fn problem_card(
    row: &GadgetRow,
    gadgets: &Entity<GadgetsModel>,
    opacity: f32,
    cx: &App,
) -> Option<AnyElement> {
    let text = gadgets.read(cx).problem(&row.id)?;
    let banner = Banner::new(
        SharedString::from(format!("problem-{}", row.id)),
        BannerKind::Error,
        problem_banner_text(text),
    );
    let id = row.id.clone();
    Some(
        div()
            .debug_selector(move || format!("problem-{id}"))
            .opacity(opacity)
            .child(banner)
            .into_any_element(),
    )
}

/// One card per note the host keeps about the gadget, in every state of
/// the row: a note about a turned-off gadget (a given-up SQL worker still
/// runs) is as true as one about a running gadget. The text is the
/// host's own, so it carries no "the gadget reported" prefix.
fn host_note_cards(
    row: &GadgetRow,
    gadgets: &Entity<GadgetsModel>,
    opacity: f32,
    cx: &App,
) -> Vec<AnyElement> {
    gadgets
        .read(cx)
        .host_notes(&row.id)
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let selector = format!("host-note-{}-{index}", row.id);
            let banner = Banner::new(
                SharedString::from(selector.clone()),
                BannerKind::Notice,
                text.clone(),
            );
            div()
                .debug_selector(move || selector.clone())
                .opacity(opacity)
                .child(banner)
                .into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
    use serde_json::{Value, json};
    use torchsnap_core::wasm::manifest::Manifest;
    use torchsnap_platform::Platform as AppPlatform;

    use super::*;
    use crate::app_state::{AppState, Models};
    use crate::models::gadgets::MIN_RETRY_DISPLAY;
    use crate::models::launcher_session::LauncherSession;
    use crate::ports::PortError;
    use crate::shell::registry;
    use crate::shell::spec::OpenRequest;
    use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
    use crate::test_support::install::{FakeInstall, install_model, pending_gadget, request};
    use crate::test_support::settings::{FakeSettings, settings_model};

    #[test]
    fn row_texts_are_unique_across_rows_and_parts() {
        let ids: Vec<_> = [
            row_text("calculator", "name", "Calculator"),
            row_text("calculator", "description", "Calculator"),
            row_text("bangs", "name", "Calculator"),
            row_text("calculator", "group-0", "Network"),
            row_text("calculator", "group-0-entry-0", "Network"),
        ]
        .iter()
        .map(|text| text.id().cloned())
        .collect();
        for (i, id) in ids.iter().enumerate() {
            assert!(id.is_some());
            assert!(!ids[i + 1..].contains(id), "text {i} repeats an id");
        }
    }

    // =========================================================
    // Row data
    // =========================================================

    fn description(id: &str, name: &str, source: GadgetSourceKind) -> GadgetDescription {
        GadgetDescription {
            source,
            ..native(id, name)
        }
    }

    fn row(source: GadgetSourceKind, change: Option<PendingGadget>) -> GadgetRow {
        GadgetRow {
            id: "weather".to_owned(),
            name: "Weather".to_owned(),
            description: String::new(),
            icon: GadgetIconRef::Iconify("heroicons:cube"),
            source,
            version: Some("1.0.0".to_owned()),
            permissions: Vec::new(),
            loaded: true,
            change,
        }
    }

    fn change(kind: PendingKind, version: Option<&str>, previous: Option<&str>) -> PendingGadget {
        PendingGadget {
            kind,
            name: "Weather".to_owned(),
            description: "Forecasts".to_owned(),
            version: version.map(str::to_owned),
            previous_version: previous.map(str::to_owned),
        }
    }

    #[test]
    fn loaded_gadgets_come_first_in_the_hosts_order_and_installs_follow_by_name() {
        let gadgets = [
            description("zeta", "Zeta", GadgetSourceKind::Builtin),
            description("alpha", "Alpha", GadgetSourceKind::System),
        ];
        let pending = HashMap::from([
            ("yarn".to_owned(), pending_named("Yarn")),
            ("bolt".to_owned(), pending_named("bolt")),
            ("alpha".to_owned(), pending_named("Alpha")),
        ]);

        let rows = rows(&gadgets, &pending);

        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["zeta", "alpha", "bolt", "yarn"]);
        assert!(rows[0].loaded && rows[0].change.is_none());
        assert!(rows[1].loaded && rows[1].change.is_some());
        assert!(!rows[2].loaded && rows[2].source == GadgetSourceKind::User);
    }

    fn pending_named(name: &str) -> PendingGadget {
        PendingGadget {
            name: name.to_owned(),
            ..pending_gadget(PendingKind::Installed)
        }
    }

    #[test]
    fn a_gadget_the_host_does_not_list_has_no_row() {
        // Core drops a gadget without a source kind from the list, so
        // the page has nothing to show for it.
        assert!(rows(&[], &HashMap::new()).is_empty());
    }

    #[test]
    fn a_rows_permissions_come_from_its_manifest() {
        let manifest = Manifest::parse(
            r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            [permissions]
            clipboard = true
            "#,
        )
        .expect("the manifest parses");
        let gadget = GadgetDescription {
            permissions: manifest.permissions,
            ..description("weather", "Weather", GadgetSourceKind::User)
        };

        let rows = rows(&[gadget], &HashMap::new());

        assert_eq!(rows[0].permissions.len(), 1);
    }

    #[test]
    fn the_version_is_the_running_one_or_the_change_of_version() {
        let version =
            |change: Option<PendingGadget>| version_text(&row(GadgetSourceKind::User, change));
        assert_eq!(version(None).as_deref(), Some("1.0.0"));
        assert_eq!(
            version(Some(change(
                PendingKind::Replaced,
                Some("2.0.0"),
                Some("1.0.0")
            )))
            .as_deref(),
            Some("1.0.0 → 2.0.0")
        );
        assert_eq!(
            version(Some(change(PendingKind::Uninstalled, None, Some("1.0.0")))).as_deref(),
            Some("1.0.0")
        );
        assert_eq!(
            version(Some(change(PendingKind::Installed, Some("1.0.0"), None))).as_deref(),
            Some("1.0.0")
        );
        let native = GadgetRow {
            version: None,
            ..row(GadgetSourceKind::Builtin, None)
        };
        assert_eq!(version_text(&native), None);
    }

    #[test]
    fn each_kind_of_change_says_what_the_restart_does() {
        let text = |kind, version| pending_text(&change(kind, version, Some("1.0.0")));
        assert_eq!(
            text(PendingKind::Installed, Some("1.0.0")),
            "Installs on restart"
        );
        assert_eq!(
            text(PendingKind::Replaced, Some("2.0.0")),
            "Updates to 2.0.0 on restart"
        );
        assert_eq!(
            text(PendingKind::Reinstalled, Some("1.0.0")),
            "Reinstalls 1.0.0 on restart"
        );
        assert_eq!(text(PendingKind::Uninstalled, None), "Removed on restart");
    }

    #[test]
    fn a_gadget_that_is_not_running_or_will_not_is_dimmed_and_one_that_is_replaced_is_not() {
        let dimmed = |kind| is_dimmed(&row(GadgetSourceKind::User, Some(change(kind, None, None))));
        assert!(dimmed(PendingKind::Installed));
        assert!(dimmed(PendingKind::Uninstalled));
        assert!(dimmed(PendingKind::Reinstalled));
        assert!(!dimmed(PendingKind::Replaced));
        assert!(!is_dimmed(&row(GadgetSourceKind::User, None)));
    }

    #[test]
    fn the_switch_is_off_limits_until_the_restart_that_installs_or_removes_the_gadget() {
        let disabled =
            |kind| is_switch_disabled(&row(GadgetSourceKind::User, Some(change(kind, None, None))));
        assert!(disabled(PendingKind::Uninstalled));
        assert!(!disabled(PendingKind::Replaced));
        assert!(!is_switch_disabled(&row(GadgetSourceKind::User, None)));
        let unloaded = GadgetRow {
            loaded: false,
            ..row(GadgetSourceKind::User, None)
        };
        assert!(is_switch_disabled(&unloaded));
    }

    #[test]
    fn the_shared_rule_disables_for_an_unloaded_gadget_or_a_removal_only() {
        let removal = change(PendingKind::Uninstalled, None, None);
        let update = change(PendingKind::Replaced, None, None);
        assert!(!switch_disabled(true, None));
        assert!(!switch_disabled(true, Some(&update)));
        assert!(switch_disabled(true, Some(&removal)));
        assert!(switch_disabled(false, None));
    }

    #[test]
    fn the_trailing_slot_holds_undo_then_uninstall_then_the_source_badge() {
        let pending = Some(change(PendingKind::Replaced, None, None));
        assert_eq!(
            trailing(&row(GadgetSourceKind::User, pending)),
            Trailing::Undo
        );
        assert_eq!(
            trailing(&row(GadgetSourceKind::User, None)),
            Trailing::Uninstall
        );
        for kind in [
            GadgetSourceKind::Builtin,
            GadgetSourceKind::System,
            GadgetSourceKind::Dev,
        ] {
            assert_eq!(trailing(&row(kind, None)), Trailing::Badge(kind));
        }
    }

    #[test]
    fn every_source_badge_has_a_label_and_a_reason() {
        let labels: Vec<&str> = [
            GadgetSourceKind::Builtin,
            GadgetSourceKind::System,
            GadgetSourceKind::User,
            GadgetSourceKind::Dev,
        ]
        .into_iter()
        .map(|kind| badge_text(kind).0)
        .collect();
        assert_eq!(labels, ["Built-in", "Bundled", "User", "Dev"]);
    }

    #[test]
    fn the_permission_line_names_the_groups_and_flags_broad_access() {
        let manifest = Manifest::parse(
            r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            [permissions]
            clipboard = true
            [[permissions.command]]
            binary = "git"
            "#,
        )
        .expect("the manifest parses");
        let items = declared_permission_items(
            manifest.permissions.as_ref(),
            torchsnap_core::gadget_install::review::database_bytes(&manifest),
        );
        let groups = group_permissions(&items, &[], Platform::MacOs);

        assert_eq!(
            permission_summary(GadgetSourceKind::User, &groups),
            PermissionSummary::Groups {
                titles: vec!["Runs programs", "Clipboard"],
                broad: true,
            }
        );
        assert_eq!(
            permission_summary(GadgetSourceKind::User, &[]),
            PermissionSummary::None
        );
        assert_eq!(
            permission_summary(GadgetSourceKind::Builtin, &groups),
            PermissionSummary::NotListed
        );
    }

    // =========================================================
    // The page in a window
    // =========================================================

    struct Rig {
        gadgets: Arc<FakeGadgets>,
        install: Arc<FakeInstall>,
        settings: Entity<SettingsModel>,
    }

    /// The app state over fakes. `gadgets` are the listed ones.
    fn app(
        cx: &mut TestAppContext,
        gadgets: Vec<GadgetDescription>,
        queue: Vec<torchsnap_core::gadget_install::InstallRequestView>,
        pending: Vec<(&'static str, PendingGadget)>,
    ) -> Rig {
        let gadget_fake = FakeGadgets::new(gadgets);
        let install_fake = FakeInstall::new(queue, pending);
        let (gadget_port, install_port) = (gadget_fake.clone(), install_fake.clone());
        let settings = cx.update(|cx| {
            let settings = settings_model(FakeSettings::new([]), cx);
            let gadgets = gadgets_model(gadget_port, settings.clone(), cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let mut state = AppState::new(AppPlatform::unsupported());
            state.models = Some(Models {
                settings: settings.clone(),
                gadgets,
                launcher_session,
            });
            cx.set_global(state);
            let installs = install_model(install_port, cx);
            crate::install::provide(installs, cx);
            crate::shortcuts::init(crate::test_support::shortcuts::FakeShortcuts::new([]), cx);
            cx.set_global(crate::models::login_item::PoolOverride::test_executor());
            crate::windows::settings::init(cx);
            cx.bind_keys(crate::keymap::all_bindings());
            settings
        });
        Rig {
            gadgets: gadget_fake,
            install: install_fake,
            settings,
        }
    }

    fn open_gadgets(cx: &mut TestAppContext) -> VisualTestContext {
        let request = OpenRequest::Settings {
            section: Some("gadgets".to_owned()),
        };
        cx.update(|cx| registry::open(request, cx)).expect("opens");
        let handle = cx
            .update(|cx| registry::window_handle::<Settings>(cx))
            .expect("the window is open");
        let visual = VisualTestContext::from_window(handle.into(), cx);
        visual.run_until_parked();
        visual
    }

    fn leak(selector: String) -> &'static str {
        Box::leak(selector.into_boxed_str())
    }

    fn has(cx: &mut VisualTestContext, kind: &str, id: &str) -> bool {
        cx.debug_bounds(leak(format!("gadget-{kind}-{id}")))
            .is_some()
    }

    fn click_on(cx: &mut VisualTestContext, kind: &str, id: &str) {
        let bounds = cx
            .debug_bounds(leak(format!("gadget-{kind}-{id}")))
            .expect("the control is on the page");
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }

    fn stored(rig: &Rig, cx: &mut VisualTestContext, key: &str) -> Option<Value> {
        rig.settings
            .read_with(cx, |settings, _| settings.get_raw(key).cloned())
    }

    #[test]
    fn the_empty_line_is_a_text_node_below_the_page() {
        use gpui::{Element, accesskit::Node};
        use torchsnap_ui::a11y::Role;

        let line = empty_text();
        assert_eq!(line.text().as_ref(), "No gadgets registered.");
        assert_eq!(Element::a11y_role(&line), Some(Role::Label));
        let mut node = Node::new(Role::Label);
        Element::write_a11y_info(&line, &mut node);
        assert_eq!(node.value(), Some("No gadgets registered."));
        assert_eq!(
            line.id(),
            Some(&ElementId::from((ElementId::from("gadgets-page"), "empty")))
        );
    }

    #[gpui::test]
    fn the_switch_writes_the_enabled_key_and_a_second_press_turns_it_back_on(
        cx: &mut TestAppContext,
    ) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        let mut cx = open_gadgets(cx);

        click_on(&mut cx, "switch", "calculator");
        assert_eq!(
            stored(&rig, &mut cx, "enabled.calculator"),
            Some(json!(false))
        );

        click_on(&mut cx, "switch", "calculator");
        assert_eq!(
            stored(&rig, &mut cx, "enabled.calculator"),
            Some(json!(true))
        );
    }

    #[gpui::test]
    fn the_switch_of_a_gadget_removed_on_restart_does_nothing(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description("weather", "Weather", GadgetSourceKind::User)],
            Vec::new(),
            vec![("weather", pending_gadget(PendingKind::Uninstalled))],
        );
        let mut cx = open_gadgets(cx);

        click_on(&mut cx, "switch", "weather");

        assert_eq!(stored(&rig, &mut cx, "enabled.weather"), None);
    }

    #[gpui::test]
    fn a_user_gadget_has_uninstall_and_pressing_it_asks_the_port(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description("weather", "Weather", GadgetSourceKind::User)],
            Vec::new(),
            Vec::new(),
        );
        let mut cx = open_gadgets(cx);
        assert!(has(&mut cx, "uninstall", "weather"));
        assert!(!has(&mut cx, "undo", "weather"));

        click_on(&mut cx, "uninstall", "weather");

        assert_eq!(rig.install.calls(), ["uninstall weather"]);
    }

    #[gpui::test]
    fn a_gadget_with_a_pending_change_has_undo_in_place_of_uninstall(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description("weather", "Weather", GadgetSourceKind::User)],
            Vec::new(),
            vec![("weather", pending_gadget(PendingKind::Replaced))],
        );
        let mut cx = open_gadgets(cx);
        assert!(has(&mut cx, "undo", "weather"));
        assert!(!has(&mut cx, "uninstall", "weather"));

        click_on(&mut cx, "undo", "weather");

        assert_eq!(rig.install.calls(), ["undo weather"]);
    }

    #[gpui::test]
    fn gadgets_that_cannot_be_removed_have_a_badge_and_no_button(cx: &mut TestAppContext) {
        app(
            cx,
            vec![
                description("clipboard-manager", "Clipboard", GadgetSourceKind::Builtin),
                description("calculator", "Calculator", GadgetSourceKind::System),
            ],
            Vec::new(),
            Vec::new(),
        );
        let mut cx = open_gadgets(cx);
        for id in ["clipboard-manager", "calculator"] {
            assert!(has(&mut cx, "switch", id));
            assert!(!has(&mut cx, "uninstall", id));
            assert!(!has(&mut cx, "undo", id));
        }
    }

    #[gpui::test]
    fn an_install_waiting_for_the_restart_gets_a_row_without_a_working_switch(
        cx: &mut TestAppContext,
    ) {
        let rig = app(
            cx,
            Vec::new(),
            Vec::new(),
            vec![("forecast", pending_gadget(PendingKind::Installed))],
        );
        let mut cx = open_gadgets(cx);
        assert!(has(&mut cx, "undo", "forecast"));

        click_on(&mut cx, "switch", "forecast");

        assert_eq!(stored(&rig, &mut cx, "enabled.forecast"), None);
    }

    #[gpui::test]
    fn an_install_during_the_session_adds_its_row_at_once(cx: &mut TestAppContext) {
        let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
        let mut cx_window = open_gadgets(cx);
        assert!(!has(&mut cx_window, "undo", "forecast"));

        rig.install
            .set_pending([("forecast", pending_gadget(PendingKind::Installed))]);
        cx_window.run_until_parked();

        assert!(has(&mut cx_window, "undo", "forecast"));
    }

    #[gpui::test]
    fn a_gadget_that_failed_to_start_shows_a_card_whose_retry_starts_it_again(
        cx: &mut TestAppContext,
    ) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        rig.gadgets.set_failures([("calculator", "no memory")]);
        let mut cx = open_gadgets(cx);
        assert!(
            cx.debug_bounds("banner-action").is_some(),
            "the card shows Retry"
        );

        let retry = cx.debug_bounds("banner-action").expect("Retry");
        cx.simulate_click(retry.center(), Modifiers::none());
        cx.run_until_parked();

        assert!(
            rig.gadgets
                .calls()
                .contains(&"retry_enable calculator".to_owned())
        );
        assert!(
            cx.debug_bounds("banner-action").is_none(),
            "Retrying... has no button"
        );
        cx.executor().advance_clock(MIN_RETRY_DISPLAY);
        cx.run_until_parked();
        assert!(cx.debug_bounds("banner-action").is_some());
    }

    #[gpui::test]
    fn each_gadget_the_loader_skipped_gets_a_card_and_a_clean_start_gets_none(
        cx: &mut TestAppContext,
    ) {
        use crate::test_support::gadgets::load_failure;
        let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
        let mut cx_window = open_gadgets(cx);
        assert!(cx_window.debug_bounds("gadget-load-failure-0").is_none());

        rig.gadgets.set_load_failures(vec![
            load_failure("Weather", "manifest.toml is not valid"),
            load_failure("notes.tsgadget", "not a zip archive"),
        ]);
        rig.gadgets
            .announce(crate::ports::gadgets::GadgetsChange::Resync);
        cx_window.run_until_parked();

        assert!(cx_window.debug_bounds("gadget-load-failure-0").is_some());
        assert!(cx_window.debug_bounds("gadget-load-failure-1").is_some());
        assert!(cx_window.debug_bounds("gadget-load-failure-2").is_none());
    }

    /// Announces the failures the fake host reports, the way a start that
    /// skipped gadgets does.
    fn fail_to_load(
        rig: &Rig,
        cx: &mut VisualTestContext,
        failures: Vec<torchsnap_core::gadget_host::LoadFailure>,
    ) {
        rig.gadgets.set_load_failures(failures);
        rig.gadgets
            .announce(crate::ports::gadgets::GadgetsChange::Resync);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_banner_of_a_failed_load_in_the_gadgets_directory_uninstalls_it(cx: &mut TestAppContext) {
        use crate::test_support::gadgets::load_failure_at;
        use crate::test_support::install::unloaded_archive;
        let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
        let mut cx = open_gadgets(cx);
        let path = unloaded_archive("weather");

        fail_to_load(
            &rig,
            &mut cx,
            vec![load_failure_at(
                "Weather",
                Some(&path),
                "version is no semver",
            )],
        );

        let button = cx
            .debug_bounds("load-failure-uninstall-action")
            .expect("the banner offers Uninstall");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            rig.install.calls(),
            ["uninstall-unloaded /data/gadgets/weather.torchsnap"]
        );
    }

    #[gpui::test]
    fn a_double_click_on_the_uninstall_of_a_failed_load_makes_one_call(cx: &mut TestAppContext) {
        use crate::test_support::gadgets::load_failure_at;
        use crate::test_support::install::unloaded_archive;
        let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
        let mut cx = open_gadgets(cx);
        fail_to_load(
            &rig,
            &mut cx,
            vec![load_failure_at(
                "Weather",
                Some(&unloaded_archive("weather")),
                "version is no semver",
            )],
        );
        let button = cx
            .debug_bounds("load-failure-uninstall-action")
            .expect("the banner offers Uninstall");

        cx.simulate_click(button.center(), Modifiers::none());
        cx.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();

        // The restart bar that the first click brings in takes the place
        // of the banner, so the second click may land on its button.
        let uninstalls = rig
            .install
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("uninstall-unloaded"))
            .count();
        assert_eq!(uninstalls, 1);
    }

    #[gpui::test]
    fn the_banner_of_a_failure_that_is_no_archive_of_the_gadgets_directory_offers_no_uninstall(
        cx: &mut TestAppContext,
    ) {
        use crate::test_support::gadgets::load_failure_at;
        use std::path::Path;
        let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
        let mut cx = open_gadgets(cx);

        fail_to_load(
            &rig,
            &mut cx,
            vec![
                load_failure_at("No path", None, "compiled in"),
                load_failure_at(
                    "Elsewhere",
                    Some(Path::new("/elsewhere/gadgets/weather.torchsnap")),
                    "not valid",
                ),
                load_failure_at(
                    "Directory form",
                    Some(Path::new("/data/gadgets/weather")),
                    "not valid",
                ),
                load_failure_at(
                    "Backup",
                    Some(Path::new("/data/gadgets/.weather.torchsnap.prev")),
                    "not valid",
                ),
            ],
        );

        for index in 0..4 {
            assert!(
                cx.debug_bounds(leak(format!("gadget-load-failure-{index}")))
                    .is_some(),
                "banner {index}"
            );
        }
        assert!(cx.debug_bounds("load-failure-uninstall-action").is_none());
    }

    #[gpui::test]
    fn the_banner_of_a_failed_load_whose_id_a_loaded_gadget_has_offers_no_uninstall(
        cx: &mut TestAppContext,
    ) {
        use crate::test_support::gadgets::load_failure_at;
        use crate::test_support::install::unloaded_archive;
        let rig = app(
            cx,
            vec![description("weather", "Weather", GadgetSourceKind::User)],
            Vec::new(),
            Vec::new(),
        );
        let mut cx = open_gadgets(cx);

        fail_to_load(
            &rig,
            &mut cx,
            vec![load_failure_at(
                "Weather",
                Some(&unloaded_archive("weather")),
                "the name is taken",
            )],
        );

        assert!(cx.debug_bounds("gadget-load-failure-0").is_some());
        assert!(cx.debug_bounds("load-failure-uninstall-action").is_none());
    }

    #[gpui::test]
    fn a_failed_load_removed_on_restart_gives_its_banner_to_a_row_with_undo(
        cx: &mut TestAppContext,
    ) {
        use crate::test_support::gadgets::load_failure_at;
        use crate::test_support::install::unloaded_archive;
        let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
        let mut cx = open_gadgets(cx);
        fail_to_load(
            &rig,
            &mut cx,
            vec![load_failure_at(
                "Weather",
                Some(&unloaded_archive("weather")),
                "version is no semver",
            )],
        );
        assert!(cx.debug_bounds("gadget-load-failure-0").is_some());

        rig.install
            .set_pending([("weather", pending_gadget(PendingKind::Uninstalled))]);
        cx.run_until_parked();

        assert!(
            cx.debug_bounds("gadget-load-failure-0").is_none(),
            "the row stands in for the banner"
        );
        assert!(has(&mut cx, "undo", "weather"));

        click_on(&mut cx, "undo", "weather");
        rig.install.set_pending([]);
        cx.run_until_parked();

        assert!(cx.debug_bounds("gadget-load-failure-0").is_some());
        assert!(cx.debug_bounds("load-failure-uninstall-action").is_some());
    }

    #[gpui::test]
    fn a_switched_off_gadget_shows_no_failure_card(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        rig.gadgets.set_failures([("calculator", "no memory")]);
        let mut cx = open_gadgets(cx);

        click_on(&mut cx, "switch", "calculator");

        assert!(cx.debug_bounds("banner-action").is_none());
    }

    #[gpui::test]
    fn a_crashed_gadget_shows_its_cause_under_the_off_switch_and_no_retry(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        rig.gadgets.set_crashes([("calculator", "wasm trap")]);
        let mut cx = open_gadgets(cx);
        assert!(
            cx.debug_bounds("crash-calculator").is_none(),
            "a gadget that is on shows no crash card"
        );

        click_on(&mut cx, "switch", "calculator");

        assert!(cx.debug_bounds("crash-calculator").is_some());
        assert!(cx.debug_bounds("banner-action").is_none());
        rig.gadgets.set_crashes([]);
        cx.run_until_parked();
        assert!(cx.debug_bounds("crash-calculator").is_none());
    }

    #[gpui::test]
    fn a_gadget_that_reported_a_problem_shows_a_card_without_retry(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        let mut cx = open_gadgets(cx);
        assert!(cx.debug_bounds("problem-calculator").is_none());

        rig.gadgets
            .set_problems([("calculator", "the token expired")]);
        cx.run_until_parked();

        assert!(cx.debug_bounds("problem-calculator").is_some());
        assert!(cx.debug_bounds("banner-action").is_none());
        rig.gadgets.set_problems([]);
        cx.run_until_parked();
        assert!(cx.debug_bounds("problem-calculator").is_none());
    }

    #[gpui::test]
    fn host_notes_show_one_card_each_on_a_running_gadget(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        let mut cx = open_gadgets(cx);
        assert!(cx.debug_bounds("host-note-calculator-0").is_none());

        rig.gadgets.set_host_notes([(
            "calculator",
            vec!["pictures are not allowed", "a call took too long"],
        )]);
        cx.run_until_parked();

        assert!(cx.debug_bounds("host-note-calculator-0").is_some());
        assert!(cx.debug_bounds("host-note-calculator-1").is_some());
        assert!(cx.debug_bounds("host-note-calculator-2").is_none());
        assert!(cx.debug_bounds("banner-action").is_none());
        rig.gadgets.set_host_notes([]);
        cx.run_until_parked();
        assert!(cx.debug_bounds("host-note-calculator-0").is_none());
    }

    #[gpui::test]
    fn host_notes_stay_on_a_gadget_that_is_turned_off(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        rig.gadgets
            .set_host_notes([("calculator", vec!["the SQL worker gave up"])]);
        let mut cx = open_gadgets(cx);

        click_on(&mut cx, "switch", "calculator");

        assert!(cx.debug_bounds("host-note-calculator-0").is_some());
    }

    #[gpui::test]
    fn host_notes_show_beside_the_cause_of_a_crash(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        rig.gadgets.set_crashes([("calculator", "wasm trap")]);
        rig.gadgets
            .set_host_notes([("calculator", vec!["the SQL worker gave up"])]);
        let mut cx = open_gadgets(cx);

        click_on(&mut cx, "switch", "calculator");

        assert!(cx.debug_bounds("crash-calculator").is_some());
        assert!(cx.debug_bounds("host-note-calculator-0").is_some());
    }

    #[gpui::test]
    fn host_notes_show_beside_a_start_failure_and_a_problem(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description(
                "calculator",
                "Calculator",
                GadgetSourceKind::System,
            )],
            Vec::new(),
            Vec::new(),
        );
        rig.gadgets.set_failures([("calculator", "no memory")]);
        rig.gadgets
            .set_problems([("calculator", "the token expired")]);
        rig.gadgets
            .set_host_notes([("calculator", vec!["a call took too long"])]);
        let mut cx = open_gadgets(cx);

        assert!(cx.debug_bounds("host-note-calculator-0").is_some());
        assert!(cx.debug_bounds("problem-calculator").is_some());
    }

    #[gpui::test]
    fn the_card_of_a_gadget_removed_on_restart_offers_no_retry(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description("weather", "Weather", GadgetSourceKind::User)],
            Vec::new(),
            vec![("weather", pending_gadget(PendingKind::Uninstalled))],
        );
        rig.gadgets.set_failures([("weather", "boom")]);
        let mut cx = open_gadgets(cx);

        // The restart bar has a "Restart now" action of its own; the
        // failure card must not add a Retry beside it.
        let action = cx.debug_bounds("banner-action").expect("Restart now");
        let bar = cx.debug_bounds("restart-bar").expect("the restart bar");
        assert!(
            bar.contains(&action.center()),
            "the only action is the bar's"
        );
    }

    #[gpui::test]
    fn a_failed_uninstall_shows_its_reason_until_dismissed(cx: &mut TestAppContext) {
        let rig = app(
            cx,
            vec![description("weather", "Weather", GadgetSourceKind::User)],
            Vec::new(),
            Vec::new(),
        );
        rig.install.script_failure(
            "uninstall",
            PortError::new("The gadget was not uninstalled"),
        );
        let mut cx = open_gadgets(cx);
        assert!(cx.debug_bounds("banner-dismiss").is_none());

        click_on(&mut cx, "uninstall", "weather");
        assert!(cx.debug_bounds("banner-dismiss").is_some());

        let dismiss = cx.debug_bounds("banner-dismiss").expect("Dismiss");
        cx.simulate_click(dismiss.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("banner-dismiss").is_none());
    }

    // =========================================================
    // The install queue and the window
    // =========================================================

    fn current_page(cx: &mut VisualTestContext) -> String {
        let handle = cx
            .update(|_, cx| registry::window_handle::<Settings>(cx))
            .expect("the window is open");
        handle
            .read_with(cx, |settings, cx| settings.destination(cx).id().to_owned())
            .expect("the window is open")
    }

    #[gpui::test]
    fn a_request_arriving_brings_the_open_window_to_the_gadgets_page(cx: &mut TestAppContext) {
        let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
        let request_open = OpenRequest::Settings { section: None };
        cx.update(|cx| registry::open(request_open, cx))
            .expect("opens");
        let handle = cx
            .update(|cx| registry::window_handle::<Settings>(cx))
            .expect("open");
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        window.run_until_parked();
        assert_eq!(current_page(&mut window), "general");

        rig.install.set_queue(vec![request("r1")]);
        window.run_until_parked();

        assert_eq!(current_page(&mut window), "gadgets");
    }

    #[gpui::test]
    fn a_later_request_does_not_pull_the_user_back(cx: &mut TestAppContext) {
        let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
        let request_open = OpenRequest::Settings { section: None };
        cx.update(|cx| registry::open(request_open, cx))
            .expect("opens");
        let handle = cx
            .update(|cx| registry::window_handle::<Settings>(cx))
            .expect("open");
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        rig.install.set_queue(vec![request("r1")]);
        window.run_until_parked();
        handle
            .update(&mut window, |settings, _, cx| {
                settings.select(crate::windows::settings::Destination::General, cx);
            })
            .expect("open");

        rig.install.set_queue(vec![request("r1"), request("r2")]);
        window.run_until_parked();

        assert_eq!(current_page(&mut window), "general");
    }

    #[gpui::test]
    fn a_window_that_opens_while_requests_wait_starts_on_the_gadgets_page(cx: &mut TestAppContext) {
        app(cx, Vec::new(), vec![request("r1")], Vec::new());
        let request_open = OpenRequest::Settings { section: None };
        cx.update(|cx| registry::open(request_open, cx))
            .expect("opens");
        let handle = cx
            .update(|cx| registry::window_handle::<Settings>(cx))
            .expect("open");
        let mut window = VisualTestContext::from_window(handle.into(), cx);
        window.run_until_parked();

        assert_eq!(current_page(&mut window), "gadgets");
    }

    /// A gadget whose one command rule has a folder and a timeout bound,
    /// so its entry has two lines under the program.
    fn gadget_with_a_bounded_command() -> GadgetDescription {
        let manifest = Manifest::parse(
            r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            [[permissions.command]]
            binary = "git"
            cwd = "${home}/projects"
            timeout-ms-max = 60000
            "#,
        )
        .expect("the manifest parses");
        GadgetDescription {
            permissions: manifest.permissions,
            ..description("weather", "Weather", GadgetSourceKind::User)
        }
    }

    #[gpui::test]
    fn an_opened_card_draws_the_lines_under_each_program(cx: &mut TestAppContext) {
        app(
            cx,
            vec![gadget_with_a_bounded_command()],
            Vec::new(),
            Vec::new(),
        );
        let mut cx = open_gadgets(cx);
        let line = |index: usize| leak(format!("gadget-permission-line-weather-0-0-{index}"));
        assert!(cx.debug_bounds(line(0)).is_none(), "the card starts closed");

        let header = cx
            .debug_bounds("disclosure-header")
            .expect("the permissions header is drawn");
        cx.simulate_click(header.center(), Modifiers::none());
        cx.run_until_parked();

        assert!(cx.debug_bounds(line(0)).is_some(), "the folder line");
        assert!(cx.debug_bounds(line(1)).is_some(), "the limits line");
        assert!(cx.debug_bounds(line(2)).is_none(), "no third line");
    }

    // =========================================================
    // Window contract (architecture 9.1)
    // =========================================================

    fn user_gadget_with_a_permission() -> GadgetDescription {
        let manifest = Manifest::parse(
            r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            [permissions]
            clipboard = true
            "#,
        )
        .expect("the manifest parses");
        GadgetDescription {
            permissions: manifest.permissions,
            ..description("weather", "Weather", GadgetSourceKind::User)
        }
    }

    #[gpui::test]
    fn the_page_releases_the_window_after_close(cx: &mut TestAppContext) {
        app(
            cx,
            vec![user_gadget_with_a_permission()],
            Vec::new(),
            vec![("forecast", pending_gadget(PendingKind::Installed))],
        );
        crate::shell::testing::assert_released_after_close::<Settings>(
            OpenRequest::Settings {
                section: Some("gadgets".to_owned()),
            },
            cx,
            || {},
        );
    }

    #[gpui::test]
    fn tab_walks_the_rows_controls_and_shift_tab_walks_back(cx: &mut TestAppContext) {
        app(
            cx,
            vec![user_gadget_with_a_permission()],
            Vec::new(),
            Vec::new(),
        );
        let mut cx = open_gadgets(cx);

        let forward = crate::shell::testing::tab_order(&mut cx, true);
        let mut backward = crate::shell::testing::tab_order(&mut cx, false);
        backward.reverse();

        // The sidebar, the file picker of the drop zone, then the row's
        // switch, its permission line and Uninstall.
        assert_eq!(forward.len(), 1 + 1 + 3);
        assert_eq!(forward, backward);
    }
}
