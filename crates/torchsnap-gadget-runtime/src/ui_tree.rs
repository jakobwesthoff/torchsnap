// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// A search answer's trees on the host
//
// A gadget answers a search with up to two trees: the rows and an inline
// view. Each arrives as a table that the host has lifted out of the
// guest's memory, and each passes the model crate's validator with the
// host's caps before anything else sees it. This module turns the two
// tables into what the host works with, and lists what it noticed on the
// way: icons that failed the gate, repairs, refusals.
//
// A tree that is refused costs the gadget that tree only: a refused
// inline view never costs the rows, and a refused rows tree answers like
// "no part in the list".
// =========================================================

use std::time::{Duration, Instant};

use torchsnap_gadget_ui::ui::{FactValue, TimeStyle};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui::{Actions, Icon};
use torchsnap_gadget_ui_host::model::{
    Caps, Checked, Diagnostic, validate_inline_with, validate_results_with, validate_stats,
    validate_view_with,
};

use super::bindings::resolve_entry_icon;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_host_api::commands::types::{
    Action, EntryActions, EntryIcon, GadgetResponse, InlineAnswer, InlineOffer, ScoredEntry,
};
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
    gadget_id: &str,
    app_icons: Option<&dyn ResolveAppIcon>,
    warnings: &mut Vec<String>,
) -> Option<EntryIcon> {
    let mut slot = entry_icon(icon);
    resolve_entry_icon(&mut slot, gadget_id, app_icons, warnings);
    slot
}

/// What the launcher makes of an icon and the highlights of a checked tree:
/// the gate every icon of `gadget_id` passes and the char indices it marks
/// by. The validator runs it once, over what the tree keeps.
struct Gate<'a> {
    gadget_id: &'a str,
    app_icons: Option<&'a dyn ResolveAppIcon>,
    warnings: &'a mut Vec<String>,
}

impl torchsnap_gadget_ui_host::model::Resolve for Gate<'_> {
    type Icon = EntryIcon;

    fn icon(&mut self, icon: Icon) -> Option<EntryIcon> {
        gate_icon(icon, self.gadget_id, self.app_icons, self.warnings)
    }

    fn highlights(&mut self, text: &str, offsets: Vec<u32>) -> Vec<u32> {
        char_index_highlights(text, offsets)
    }
}

/// The highlights of a text in the unit the launcher marks by, a char
/// index. The validator counts UTF-16 units, as a row's positions do.
fn char_index_highlights(text: &str, utf16_offsets: Vec<u32>) -> Vec<u32> {
    torchsnap_base::unicode::utf16_to_char_indices(text, &utf16_offsets)
        .into_iter()
        .map(|index| u32::try_from(index).unwrap_or(u32::MAX))
        .collect()
}

pub(crate) fn entry_actions(actions: Actions<String>) -> EntryActions {
    let convert = |action: Option<torchsnap_gadget_ui::Action<String>>| {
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

/// How a time fact reads as a row of text. A row is text with no clock to
/// age it, so a relative time reads as the date and time it names, in UTC,
/// like a date-time; a date reads as the day.
fn time_text(unix_seconds: i64, style: TimeStyle) -> String {
    let Some(time) = chrono::DateTime::from_timestamp(unix_seconds, 0) else {
        return unix_seconds.to_string();
    };
    match style {
        TimeStyle::Date => time.format("%Y-%m-%d").to_string(),
        _ => time.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
    }
}

/// The rows of a `stats` answer: the facts of its one `ts.facts` root, a
/// time fact written as text by its style. The second part is the record for what the
/// validator repaired, when it repaired something. A tree it refuses is
/// the error the settings page shows.
pub(crate) fn convert_stats(
    tree: TreeJson,
) -> Result<
    (
        Vec<torchsnap_host_api::gadget_contract::StatLine>,
        Option<String>,
    ),
    String,
> {
    let checked = validate_stats(&tree, &Caps::HOST).map_err(|refusal| {
        format!("the gadget answered stats with a tree the host refused: {refusal}")
    })?;
    let repaired = repair_record("stats", &checked);
    let rows = checked
        .value
        .into_iter()
        .map(
            |(label, value)| torchsnap_host_api::gadget_contract::StatLine {
                label,
                value: match value {
                    FactValue::Text(text) => text,
                    FactValue::Time {
                        unix_seconds,
                        style,
                    } => time_text(unix_seconds, style),
                    // A fact value a newer model crate adds: its debug text
                    // keeps the row, so the page shows that something is there.
                    other => format!("{other:?}"),
                },
            },
        )
        .collect();
    Ok((rows, repaired))
}

/// Convert the tables of `gadget_id`'s answer.
///
/// `inline_permitted` is the gadget's `inline-view` permission: an inline
/// view from a gadget without it is dropped before validation.
pub(crate) fn convert_answer(
    answer: SearchAnswer,
    gadget_id: &str,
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
                            id: item.key,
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
        Some(tree) => match validate_inline_with(
            &tree,
            &Caps::HOST,
            &mut Gate {
                gadget_id,
                app_icons,
                warnings: &mut warnings,
            },
        ) {
            Ok(checked) => {
                ui_records.extend(repair_record("inline view", &checked));
                let inline = checked.value.into_parts();
                let content = inline.content;
                InlineAnswer::Offer(Box::new(InlineOffer {
                    owner: gadget_id.to_owned(),
                    key: inline.key,
                    title: inline.title,
                    score: inline.score,
                    actions: entry_actions(inline.actions),
                    content,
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
    offer.markdown = super::view_markdown::inline_documents(&offer.content);
    if let Some(images) = images {
        offer.images = images.inline_files(&offer.content, warnings);
    }
}

/// What the host makes of a view's tree.
pub(crate) struct ConvertedView {
    pub(crate) tree: torchsnap_host_api::views::TreeReply,
    /// Icons that failed the gate.
    pub(crate) warnings: Vec<String>,
    /// What the validator refused or repaired, one line each.
    pub(crate) ui_records: Vec<String>,
}

/// Validate a view's tree with the host's caps and pass its icons through
/// the gate every icon of `gadget_id` passes.
pub(crate) fn convert_view(
    tree: &TreeJson,
    gadget_id: &str,
    app_icons: Option<&dyn ResolveAppIcon>,
) -> ConvertedView {
    use torchsnap_host_api::views::TreeReply;
    let mut warnings = Vec::new();
    let mut ui_records = Vec::new();
    let tree = match validate_view_with(
        tree,
        &Caps::HOST,
        &mut Gate {
            gadget_id,
            app_icons,
            warnings: &mut warnings,
        },
    ) {
        Ok(checked) => {
            ui_records.extend(repair_record("view", &checked));
            TreeReply::Valid(std::sync::Arc::new(checked.value))
        }
        Err(refusal) => {
            ui_records.push(format!("refused the view's tree: {refusal}"));
            TreeReply::Refused(refusal.detail)
        }
    };
    ConvertedView {
        tree,
        warnings,
        ui_records,
    }
}

#[cfg(test)]
#[path = "ui_tree_tests.rs"]
mod tests;
