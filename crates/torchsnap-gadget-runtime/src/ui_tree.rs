// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// A search answer's trees on the host
//
// A gadget answers a search with up to two trees: the rows and an inline
// view, and a view call with a tree of primitives. Each arrives as a table
// that the host has lifted out of the guest's memory, and each passes the
// host's check with its caps before anything else sees it. This module
// turns the tables into what the host works with, and lists what it
// noticed on the way: icons that failed the gate, repairs, refusals.
//
// A tree that is refused costs the gadget that tree only: a refused
// inline view never costs the rows, and a refused rows tree answers like
// "no part in the list".
// =========================================================

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use torchsnap_gadget_manifest::{GadgetId, ItemId};

use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui_host::index::{TreeIndex, index};
use torchsnap_gadget_ui_host::model::{Caps, Checked, Diagnostic, validate_results_with};
use torchsnap_gadget_ui_host::{FromWire, Root};
use torchsnap_ui_kit::{Actions, Icon, InlineTree, Primitive};

use super::bindings::resolve_entry_icon;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_host_api::commands::types::{
    Action, EntryActions, EntryIcon, GadgetResponse, InlineAnswer, InlineOffer, ScoredEntry,
};
use torchsnap_host_api::views::{ParsedMarkdown, ViewTree};
use torchsnap_images::icons::ResolveAppIcon;

/// The tables of one search answer, as lifted from the guest.
#[derive(Debug, Clone, Default)]
pub(crate) struct SearchAnswer {
    pub results: Option<TreeJson>,
    pub inline: Option<TreeJson>,
}

/// What the host makes of a search answer.
#[derive(Debug)]
pub(crate) struct Converted {
    /// `None`: no batch for this gadget (see D4 of the inline plan: a
    /// gadget that takes no part in the list sends none).
    pub response: Option<GadgetResponse>,
    /// Icons that failed the gate, for the gadget's `gadget.search` log.
    pub warnings: Vec<String>,
    /// What the validator refused or repaired, for the gadget's
    /// `gadget.ui` log, one line each.
    pub ui_records: Vec<String>,
}

/// At most one repair record per window per gadget, so a gadget that
/// answers every keystroke with the same repair does not fill the log.
#[derive(Debug, Default)]
pub(crate) struct UiRecordLimiter {
    last: Option<Instant>,
}

/// What a repair record starts with. The bridge limits these and writes
/// every other record.
pub(crate) const REPAIR_RECORD_PREFIX: &str = "repaired the ";

/// How long a repair record keeps the next one out.
const REPAIR_RECORD_WINDOW: Duration = Duration::from_secs(1);

impl UiRecordLimiter {
    /// Whether a repair record may be written at `now`. An allowed call
    /// starts the next window.
    pub(crate) fn allow(&mut self, now: Instant) -> bool {
        let open = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= REPAIR_RECORD_WINDOW);
        if open {
            self.last = Some(now);
        }
        open
    }
}

/// The host's own form of `icon`. An icon this host does not know, which a
/// model crate newer than the host's could add, has no form: the node or row
/// it belonged to stays without one.
pub(crate) fn entry_icon(icon: Icon) -> Option<EntryIcon> {
    Some(match icon {
        Icon::HeroIcon(name) => EntryIcon::HeroIcon(name),
        Icon::DataUrl(data) => EntryIcon::DataUrl(data),
        Icon::AssetIcon(path) => EntryIcon::AssetIcon(path),
        Icon::Emoji(emoji) => EntryIcon::Emoji(emoji),
        Icon::AppIcon(identifier) => EntryIcon::AppIcon(identifier),
        _ => return None,
    })
}

/// Run an icon through the gate every icon of a gadget passes: relative
/// asset paths become the gadget's asset URL, app icons go through the
/// resolver, and anything else is dropped with a warning. The node or row
/// the icon belonged to stays.
fn gate_icon(
    icon: Icon,
    gadget_id: &GadgetId,
    app_icons: Option<&dyn ResolveAppIcon>,
    warnings: &mut Vec<String>,
) -> Option<EntryIcon> {
    let mut slot = entry_icon(icon);
    resolve_entry_icon(&mut slot, gadget_id, app_icons, warnings);
    slot
}

/// The gate every icon of a row of `gadget_id` passes. The validator runs
/// it once, over the rows it keeps.
struct Gate<'a> {
    gadget_id: &'a GadgetId,
    app_icons: Option<&'a dyn ResolveAppIcon>,
    warnings: &'a mut Vec<String>,
}

impl torchsnap_gadget_ui_host::model::Resolve for Gate<'_> {
    type Icon = EntryIcon;

    fn icon(&mut self, icon: Icon) -> Option<EntryIcon> {
        gate_icon(icon, self.gadget_id, self.app_icons, self.warnings)
    }
}

/// The picture icons of a checked tree that pass the gate every icon of
/// `gadget_id` passes, with what the launcher draws for each. An icon the
/// gate drops is missing from the table and draws nothing.
fn gate_icons(
    icons: &[&Icon],
    gadget_id: &GadgetId,
    app_icons: Option<&dyn ResolveAppIcon>,
    warnings: &mut Vec<String>,
) -> HashMap<Icon, EntryIcon> {
    let mut gated = HashMap::new();
    for icon in icons {
        if gated.contains_key(*icon) {
            continue;
        }
        if let Some(drawn) = gate_icon((*icon).clone(), gadget_id, app_icons, warnings) {
            gated.insert((*icon).clone(), drawn);
        }
    }
    gated
}

pub(crate) fn entry_actions(actions: Actions<String>) -> EntryActions {
    let convert = |action: Option<torchsnap_ui_kit::Action<String>>| {
        action.map(|action| Action {
            label: action.label,
            command: action.command,
            destructive: action.destructive,
        })
    };
    EntryActions {
        primary: convert(actions.primary),
        secondary: convert(actions.secondary),
        copy: convert(actions.copy),
        reveal: convert(actions.reveal),
        delete: convert(actions.delete),
        open_settings: convert(actions.open_settings),
    }
}

/// One line for what the validator repaired in a tree it accepted. The
/// validator keeps its first diagnostics and counts the rest, so a tree of
/// thousands of bad rows is one line and not thousands.
pub(crate) fn repair_record<T>(what: &str, checked: &Checked<T>) -> Option<String> {
    if checked.diagnostics.is_empty() {
        return None;
    }
    let cases: Vec<String> = checked
        .diagnostics
        .iter()
        .map(|Diagnostic { path, detail, .. }| format!("{path}: {detail}"))
        .collect();
    let mut line = format!("{REPAIR_RECORD_PREFIX}{what} tree: {}", cases.join("; "));
    if checked.omitted > 0 {
        line.push_str(&format!("; and {} more", checked.omitted));
    }
    Some(line)
}

/// Convert the tables of `gadget_id`'s answer.
///
/// `inline_permitted` is the gadget's `inline-view` permission: an inline
/// view from a gadget without it is dropped before validation.
pub(crate) fn convert_answer(
    answer: SearchAnswer,
    gadget_id: &GadgetId,
    inline_permitted: bool,
    app_icons: Option<&dyn ResolveAppIcon>,
) -> Converted {
    let mut warnings = Vec::new();
    let mut ui_records = Vec::new();

    // A rows tree that fails validation answers like no rows at all: the
    // gadget keeps its earlier rows on a refresh and takes no part in a
    // new search.
    let results = answer.results.and_then(|tree| {
        let mut gate = Gate {
            gadget_id,
            app_icons,
            warnings: &mut warnings,
        };
        match validate_results_with(&tree, &Caps::HOST, &mut gate) {
            Ok(checked) => {
                ui_records.extend(repair_record("rows", &checked));
                let entries: Vec<ScoredEntry> = checked
                    .value
                    .into_items()
                    .into_iter()
                    .map(|item| {
                        let item = item.into_parts();
                        ScoredEntry {
                            id: ItemId::from(item.key),
                            title: item.title,
                            subtitle: item.subtitle,
                            icon: item.icon,
                            score: item.score,
                            title_positions: Utf16Positions(item.title_highlights),
                            subtitle_positions: Utf16Positions(item.subtitle_highlights),
                            actions: entry_actions(item.actions),
                        }
                    })
                    .collect();
                Some(entries)
            }
            Err(refusal) => {
                ui_records.push(format!("refused the rows tree: {refusal}"));
                None
            }
        }
    });

    let inline = match answer.inline {
        None => InlineAnswer::None,
        Some(_) if !inline_permitted => {
            ui_records.push(
                "dropped the inline view: the gadget has no `inline-view` permission".to_owned(),
            );
            InlineAnswer::None
        }
        Some(tree) => match InlineTree::<String>::from_wire(&tree, Root::Inline, &Caps::HOST) {
            Ok(inline) => {
                let icons = gate_icons(
                    &index(&inline.content).icons,
                    gadget_id,
                    app_icons,
                    &mut warnings,
                );
                InlineAnswer::Offer(Box::new(InlineOffer {
                    owner: gadget_id.clone(),
                    key: inline.key,
                    title: inline.title.into_string(),
                    score: inline.score,
                    actions: entry_actions(inline.actions),
                    content: inline.content,
                    icons,
                    markdown: Default::default(),
                    images: Default::default(),
                }))
            }
            Err(refusal) => {
                ui_records.push(format!("refused the inline view: {refusal}"));
                InlineAnswer::Refused(refusal.detail)
            }
        },
    };

    // Only a gadget that may offer an inline view needs to say, with an
    // answer of its own, that it offers none now: that is how it takes
    // an earlier offer back on a refresh.
    let response = match (results, inline) {
        (Some(entries), InlineAnswer::None) => Some(GadgetResponse::Results(entries)),
        (None, InlineAnswer::None) if !inline_permitted => None,
        (results, inline) => Some(GadgetResponse::WithInline { inline, results }),
    };

    Converted {
        response,
        warnings,
        ui_records,
    }
}

/// Complete the inline offer of `response`: its markdown parsed and the
/// package files its pictures name, read through `images`, the intake of
/// the gadget's instance. Without an intake the pictures show the
/// placeholder.
pub(crate) fn complete_inline(
    response: &mut Option<GadgetResponse>,
    images: Option<&super::view_images::ImageIntake>,
    warnings: &mut Vec<String>,
) {
    let Some(GadgetResponse::WithInline {
        inline: InlineAnswer::Offer(offer),
        ..
    }) = response
    else {
        return;
    };
    let indexed = index(&offer.content);
    let markdown = owned_paths(&indexed);
    offer.markdown = super::view_markdown::inline_documents(&markdown);
    if let Some(images) = images {
        offer.images = images.inline_files(&indexed.images, warnings);
    }
}

/// The markdown nodes of an index as path and source, in tree order.
fn owned_paths<'t, A>(indexed: &TreeIndex<'t, A>) -> Vec<(String, &'t str)> {
    indexed
        .markdown
        .iter()
        .map(|(path, source)| (path.clone(), *source))
        .collect()
}

/// Parses a tree's markdown nodes, given as path and source in tree
/// order, and numbers the links it keeps.
pub(crate) type ParseMarkdown<'a> = dyn FnMut(&[(String, &str)]) -> ParsedMarkdown + 'a;

/// What the host makes of a view's tree.
pub(crate) struct ConvertedView {
    pub(crate) tree: torchsnap_host_api::views::TreeReply,
    /// Icons that failed the gate.
    pub(crate) warnings: Vec<String>,
    /// What the check refused, one line each.
    pub(crate) ui_records: Vec<String>,
}

/// Check a view's tree as the root `root` (a launcher view or a settings
/// page's) with the host's caps and derive its tables once:
/// the actions by actionable path, the overlay's dismiss command, the
/// lists and grids, the images, and the picture icons through the gate
/// every icon of `gadget_id` passes, and its markdown through `markdown`.
pub(crate) fn convert_view(
    tree: &TreeJson,
    root: Root,
    gadget_id: &GadgetId,
    app_icons: Option<&dyn ResolveAppIcon>,
    markdown: &mut ParseMarkdown<'_>,
) -> ConvertedView {
    use torchsnap_host_api::views::TreeReply;
    let mut warnings = Vec::new();
    let mut ui_records = Vec::new();
    let primitive = match Primitive::<String>::from_wire(tree, root, &Caps::HOST) {
        Ok(primitive) => primitive,
        Err(refusal) => {
            ui_records.push(format!("refused the view's tree: {refusal}"));
            return ConvertedView {
                tree: TreeReply::Refused(refusal.detail),
                warnings,
                ui_records,
            };
        }
    };

    let view = ViewTree::from_checked(primitive, markdown, |icons| {
        gate_icons(icons, gadget_id, app_icons, &mut warnings)
    });
    ConvertedView {
        tree: TreeReply::Valid(Arc::new(view)),
        warnings,
        ui_records,
    }
}

#[cfg(test)]
#[path = "ui_tree_tests.rs"]
mod tests;
