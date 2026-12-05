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
use torchsnap_ui::text::label::{Label, LabelTone, StepStyled, TextStep};

use gpui::{
    AnyElement, App, Context, ElementId, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Text, Window, div, px,
};
use serde_json::json;
use torchsnap_core::gadget_source::source::GadgetSourceKind;
use torchsnap_install::PendingGadget;
use torchsnap_install::pending::PendingKind;
use torchsnap_install::permission_groups::{PermissionGroup, Platform, group_permissions};
use torchsnap_install::review::{PermissionItem, declared_permission_items};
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
            .text_step_size(TextStep::Sm, &torchsnap_ui::theme::metrics(cx))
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
                    Label::part(
                        &ElementId::from("gadgets-page"),
                        "description",
                        "Enable, disable, install and uninstall gadgets. Built-in and \
                         bundled gadgets ship with the app and cannot be removed.",
                    )
                    .tone(LabelTone::Muted),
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

/// The text node owner of the gadget row `row_id`. The gadget id keeps the
/// nodes unique among the rows of the list.
fn row_owner(row_id: &str) -> ElementId {
    ElementId::from(SharedString::from(format!("gadget-text-{row_id}")))
}

/// A string of the gadget row `row_id`, as a text node.
fn row_text(row_id: &str, part: impl Into<SharedString>, string: impl Into<SharedString>) -> Text {
    a11y_text::text(&row_owner(row_id), part, string)
}

/// A string of the gadget row `row_id` at a step of the type scale.
fn row_label(
    row_id: &str,
    part: impl Into<SharedString>,
    string: impl Into<SharedString>,
    step: TextStep,
    tone: LabelTone,
) -> Label {
    Label::part(&row_owner(row_id), part, string)
        .step(step)
        .tone(tone)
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
            row_label(
                &row.id,
                "name",
                row.name.clone(),
                TextStep::Sm,
                LabelTone::Primary,
            )
            .medium()
            .truncate(),
        )
        .children(version_text(row).map(|version| {
            div()
                .flex_none()
                .text_step_size(TextStep::Xs, &torchsnap_ui::theme::metrics(cx))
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
            row_label(
                &row.id,
                "description",
                row.description.clone(),
                TextStep::Xs,
                LabelTone::Muted,
            )
            .truncate()
            .opacity(dim),
        );
    if let Some(change) = &row.change {
        text = text.child(
            row_label(
                &row.id,
                "change",
                pending_text(change),
                TextStep::Xs,
                LabelTone::Accent,
            )
            .opacity(dim),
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
    let groups = group_permissions(&row.permissions, &[], Platform::current());
    let quiet = |text: &'static str| {
        row_label(&row.id, "permissions", text, TextStep::Xs, LabelTone::Muted)
            .mt(px(4.))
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
                .text_step(TextStep::Xs, &torchsnap_ui::theme::metrics(cx))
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
                    .text_step(TextStep::Xs, &torchsnap_ui::theme::metrics(cx))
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
                        .text_step(TextStep::Xs, &torchsnap_ui::theme::metrics(cx))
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
#[path = "gadgets_tests.rs"]
mod tests;
