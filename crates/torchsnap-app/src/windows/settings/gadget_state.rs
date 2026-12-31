// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What is wrong with a gadget and whether it can be switched, as its row
//! on the Gadgets page and its own page show it.

use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    div,
};
use serde_json::json;
use torchsnap_base::settings::enabled_key;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_install::PendingGadget;
use torchsnap_install::pending::PendingKind;
use torchsnap_ui::controls::switch::Switch;
use torchsnap_ui::layout::banner::{Banner, BannerKind};
use torchsnap_ui::prelude::*;

use crate::models::gadgets::{GadgetsModel, crash_banner_text, problem_banner_text};
use crate::models::settings::SettingsModel;

/// What stands in place of the switch of a gadget the user can't turn off,
/// and why it does.
pub(super) const ALWAYS_ON_LABEL: &str = "Always on";
pub(super) const ALWAYS_ON_REASON: &str = "Part of Torchsnap, so you can't turn it off.";

/// One thing a gadget's state has to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum GadgetNotice {
    /// A failed start or a crash is being retried.
    Retrying,
    /// A start has taken long, which is why the switch is locked.
    Starting,
    /// The start failed. `retry` is false for a gadget that cannot be
    /// switched, which has no start to retry.
    Failed { reason: String, retry: bool },
    /// The gadget crashed and does not run. `retry` as for
    /// [`Self::Failed`].
    Crashed { retry: bool },
    /// What the running gadget reported as wrong.
    Problem(String),
    /// What the host says about the gadget, in every state of it.
    HostNote(String),
}

/// What to say about the gadget `id`. `enabled` is its setting, `change`
/// what waits for a restart. A gadget that is not loaded has nothing to
/// say.
pub(super) fn notices(
    id: &GadgetId,
    gadgets: &GadgetsModel,
    enabled: bool,
    change: Option<&PendingGadget>,
) -> Vec<GadgetNotice> {
    let loaded = gadgets.is_loaded(id);
    if !loaded {
        return Vec::new();
    }
    let mut notices = Vec::new();
    // Asked first: the host replaces the failure or the crash when the start
    // begins.
    if enabled && gadgets.is_retrying(id) {
        notices.push(GadgetNotice::Retrying);
    } else if gadgets.starts_slowly(id) {
        // Also with the switch off, which may have been pressed just before
        // the lock.
        notices.push(GadgetNotice::Starting);
    } else if enabled {
        if let Some(reason) = gadgets.enable_failure(id) {
            notices.push(GadgetNotice::Failed {
                reason: reason.to_owned(),
                retry: !switch_disabled(loaded, change),
            });
        } else if gadgets.crash(id).is_some() {
            notices.push(GadgetNotice::Crashed {
                retry: !switch_disabled(loaded, change),
            });
        }
    }
    if enabled {
        notices.extend(
            gadgets
                .problem(id)
                .map(|text| GadgetNotice::Problem(text.to_owned())),
        );
    }
    notices.extend(
        gadgets
            .host_notes(id)
            .into_iter()
            .map(|text| GadgetNotice::HostNote(text.to_owned())),
    );
    notices
}

/// The banners of `notices`, one each, at `opacity` under a dimmed row.
pub(super) fn banners(
    id: &GadgetId,
    notices: Vec<GadgetNotice>,
    opacity: f32,
    gadgets: &Entity<GadgetsModel>,
    cx: &App,
) -> Vec<AnyElement> {
    let name = gadgets.read(cx).name_of(id);
    let mut host_notes = 0;
    notices
        .into_iter()
        .map(|notice| {
            let (selector, kind, text) = match &notice {
                GadgetNotice::Retrying => (
                    format!("start-failure-{id}"),
                    BannerKind::Notice,
                    format!("Retrying {name}..."),
                ),
                GadgetNotice::Starting => (
                    format!("starting-{id}"),
                    BannerKind::Notice,
                    format!("Starting {name}..."),
                ),
                GadgetNotice::Failed { reason, .. } => (
                    format!("start-failure-{id}"),
                    BannerKind::Error,
                    format!("{name} failed to start: {reason}"),
                ),
                GadgetNotice::Crashed { .. } => (
                    format!("crash-{id}"),
                    BannerKind::Error,
                    crash_banner_text(&name),
                ),
                GadgetNotice::Problem(text) => (
                    format!("problem-{id}"),
                    BannerKind::Error,
                    problem_banner_text(text),
                ),
                // The host's text is its own, so it carries no "the
                // gadget reported" prefix.
                GadgetNotice::HostNote(text) => {
                    let selector = format!("host-note-{id}-{host_notes}");
                    host_notes += 1;
                    (selector, BannerKind::Notice, text.clone())
                }
            };
            let banner = Banner::new(SharedString::from(selector.clone()), kind, text);
            let card = div().debug_selector(move || selector.clone());
            match notice {
                // A button keeps its full strength under a dimmed row, so
                // only the icon and the message of this banner fade.
                GadgetNotice::Failed { retry: true, .. }
                | GadgetNotice::Crashed { retry: true } => {
                    let gadgets = gadgets.clone();
                    let id = id.clone();
                    card.child(banner.dimmed(opacity).action("Retry", move |_, cx| {
                        gadgets.update(cx, |model, cx| model.retry_enable(&id, cx));
                    }))
                }
                GadgetNotice::Failed { .. }
                | GadgetNotice::Crashed { .. }
                | GadgetNotice::Retrying
                | GadgetNotice::Starting => card.child(banner.dimmed(opacity)),
                GadgetNotice::Problem(_) | GadgetNotice::HostNote(_) => {
                    card.opacity(opacity).child(banner)
                }
            }
            .into_any_element()
        })
        .collect()
}

/// The switch of a gadget cannot be used while the gadget is not loaded or
/// is removed on restart.
pub(super) fn switch_disabled(loaded: bool, change: Option<&PendingGadget>) -> bool {
    !loaded || change.is_some_and(|change| change.kind == PendingKind::Uninstalled)
}

/// What waits for a restart, as a gadget's row and page say it.
pub(super) fn pending_text(change: &PendingGadget) -> String {
    let version = change.version.as_deref().unwrap_or_default();
    match change.kind {
        PendingKind::Installed => "Installs on restart".to_owned(),
        PendingKind::Replaced => format!("Updates to {version} on restart"),
        PendingKind::Reinstalled => format!("Reinstalls {version} on restart"),
        PendingKind::Uninstalled => "Removed on restart".to_owned(),
    }
}

/// The switch that turns the gadget `id` on and off. It is locked while the
/// gadget starts: a press writes nothing, and once the start has taken long
/// the switch looks disabled too. A disabled look from the first moment would
/// flicker at every quick start and take the keyboard focus away.
pub(super) fn enable_switch(
    id: &GadgetId,
    name: &str,
    enabled: bool,
    disabled: bool,
    gadgets: &Entity<GadgetsModel>,
    settings: &Entity<SettingsModel>,
    cx: &App,
) -> Switch {
    let key = enabled_key(id);
    let disabled = disabled || gadgets.read(cx).starts_slowly(id);
    let (id_pressed, gadgets, settings) = (id.clone(), gadgets.clone(), settings.clone());
    Switch::new(
        SharedString::from(format!("gadget-enabled-{id}")),
        enabled,
        format!("Enable {name}"),
    )
    .disabled(disabled)
    .on_change(move |value, _, cx| {
        if gadgets.read(cx).is_starting(&id_pressed) {
            return;
        }
        settings.update(cx, |settings, cx| {
            settings.set_raw(&key, json!(*value), cx);
        });
    })
}
