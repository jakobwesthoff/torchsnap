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

use torchsnap_gadget_ui::model::{
    Caps, Checked, Diagnostic, validate_inline, validate_results, validate_stats, validate_view,
};
use torchsnap_gadget_ui::ui::{FactValue, TimeStyle};
use torchsnap_gadget_ui::wire::WireTree;
use torchsnap_gadget_ui::{Actions, Icon};

use super::bindings::{ResolveAppIcon, resolve_entry_icon};
use crate::commands::types::{
    Action, EntryActions, EntryIcon, GadgetResponse, InlineAnswer, InlineOffer, ScoredEntry,
};
use crate::unicode::Utf16Positions;

/// The tables of one search answer, as lifted from the guest.
#[derive(Debug, Clone, Default)]
pub(crate) struct SearchAnswer {
    pub results: Option<WireTree>,
    pub inline: Option<WireTree>,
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
    tree: WireTree,
) -> Result<(Vec<crate::gadgets::StatLine>, Option<String>), String> {
    let checked = validate_stats(&tree, &Caps::HOST).map_err(|refusal| {
        format!("the gadget answered stats with a tree the host refused: {refusal}")
    })?;
    let repaired = repair_record("stats", &checked);
    let rows = checked
        .value
        .into_iter()
        .map(|(label, value)| crate::gadgets::StatLine {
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
        })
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
    let results = answer
        .results
        .and_then(|tree| match validate_results(&tree, &Caps::HOST) {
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
                            icon: item.icon.and_then(|icon| {
                                gate_icon(icon, gadget_id, app_icons, &mut warnings)
                            }),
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
        });

    let inline = match answer.inline {
        None => InlineAnswer::None,
        Some(_) if !inline_permitted => {
            ui_records.push(
                "dropped the inline view: the gadget has no `inline-view` permission".to_owned(),
            );
            InlineAnswer::None
        }
        Some(tree) => match validate_inline(&tree, &Caps::HOST) {
            Ok(checked) => {
                ui_records.extend(repair_record("inline view", &checked));
                let inline = checked.value.into_parts();
                let content = inline
                    .content
                    .map_icons(&mut |icon| gate_icon(icon, gadget_id, app_icons, &mut warnings));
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
    pub(crate) tree: crate::views::TreeReply,
    /// Icons that failed the gate.
    pub(crate) warnings: Vec<String>,
    /// What the validator refused or repaired, one line each.
    pub(crate) ui_records: Vec<String>,
}

/// Validate a view's tree with the host's caps and pass its icons through
/// the gate every icon of `gadget_id` passes.
pub(crate) fn convert_view(
    tree: &WireTree,
    gadget_id: &str,
    app_icons: Option<&dyn ResolveAppIcon>,
) -> ConvertedView {
    use crate::views::TreeReply;
    let mut warnings = Vec::new();
    let mut ui_records = Vec::new();
    let tree = match validate_view(tree, &Caps::HOST) {
        Ok(checked) => {
            ui_records.extend(repair_record("view", &checked));
            let view = checked
                .value
                .map_icons(&mut |icon| gate_icon(icon, gadget_id, app_icons, &mut warnings));
            TreeReply::Valid(std::sync::Arc::new(view))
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
mod tests {
    use super::*;
    use torchsnap_gadget_ui::Scored;
    use torchsnap_gadget_ui::model;
    use torchsnap_gadget_ui::ui;
    use torchsnap_gadget_ui::wire::{WireNode, WireTree};
    use torchsnap_gadget_ui::{Prop, Value};

    fn rows_tree(rows: Vec<Scored<&'static str>>) -> WireTree {
        model::encode_results(&rows, |command| Ok((*command).to_owned())).tree
    }

    fn inline_tree(title: &str) -> WireTree {
        ui::inline("answer", title, ui::content::value("4", "2+2"))
            .primary("Copy to Clipboard", "copy")
            .copy("copy")
            .scored(900)
            .encode_with(|command| Ok((*command).to_owned()))
            .expect("encodes")
    }

    #[test]
    fn a_rows_action_that_cannot_be_undone_keeps_its_flag() {
        let actions = torchsnap_gadget_ui::Actions::new()
            .primary("Open", "open".to_owned())
            .delete(torchsnap_gadget_ui::Action::new("remove".to_owned()).destructive());
        let converted = entry_actions(actions);
        assert!(!converted.primary.expect("filled").destructive);
        assert!(converted.delete.expect("filled").destructive);
    }

    fn answer(results: Option<WireTree>, inline: Option<WireTree>) -> SearchAnswer {
        SearchAnswer { results, inline }
    }

    fn convert(answer: SearchAnswer, permitted: bool) -> Converted {
        convert_answer(answer, "calc", permitted, None)
    }

    fn entries(converted: &Converted) -> &[ScoredEntry] {
        match converted.response.as_ref().expect("a response") {
            GadgetResponse::Results(entries) => entries,
            GadgetResponse::WithInline {
                results: Some(entries),
                ..
            } => entries,
            other => panic!("expected rows, got {other:?}"),
        }
    }

    // ---- rows ------------------------------------------------

    #[test]
    fn rows_become_entries_with_every_field_and_the_commands_untouched() {
        let rows = vec![
            ui::item("b", "Beta")
                .subtitle("Second")
                .icon(Icon::HeroIcon("bolt".into()))
                .title_highlights(vec![0, 2])
                .subtitle_highlights(vec![1])
                .primary("Open", "open-b")
                .copy("copy-b")
                .scored(900),
            ui::item("a", "Alpha").scored(5),
        ];
        let converted = convert(answer(Some(rows_tree(rows)), None), false);

        assert!(converted.warnings.is_empty());
        assert!(converted.ui_records.is_empty());
        let entries = entries(&converted);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "b");
        assert_eq!(entries[0].title, "Beta");
        assert_eq!(entries[0].subtitle.as_deref(), Some("Second"));
        assert_eq!(entries[0].icon, Some(EntryIcon::HeroIcon("bolt".into())));
        assert_eq!(entries[0].score, 900);
        assert_eq!(entries[0].title_positions.0, vec![0, 2]);
        assert_eq!(entries[0].subtitle_positions.0, vec![1]);
        assert_eq!(
            entries[0].actions.primary,
            Some(Action::labeled("Open", "open-b".to_owned()))
        );
        assert_eq!(
            entries[0].actions.copy,
            Some(Action::unlabeled("copy-b".to_owned()))
        );
        assert_eq!(entries[1].id, "a");
        assert_eq!(entries[1].actions.iter().count(), 0);
    }

    #[test]
    fn an_empty_rows_tree_is_an_empty_batch_that_evicts() {
        let converted = convert(answer(Some(rows_tree(vec![])), None), false);
        assert!(matches!(
            converted.response,
            Some(GadgetResponse::Results(ref rows)) if rows.is_empty()
        ));
    }

    #[test]
    fn no_rows_and_no_inline_is_no_batch() {
        let converted = convert(answer(None, None), false);
        assert!(converted.response.is_none());
        assert!(converted.ui_records.is_empty());
    }

    #[test]
    fn a_gadget_with_the_inline_permission_that_sends_nothing_takes_its_inline_back() {
        let converted = convert(answer(None, None), true);
        assert!(matches!(
            converted.response,
            Some(GadgetResponse::WithInline {
                inline: InlineAnswer::None,
                results: None
            })
        ));
    }

    #[test]
    fn a_rows_tree_the_validator_refuses_counts_as_no_rows_and_is_recorded() {
        let mut tree = rows_tree(vec![ui::item("a", "A").scored(1)]);
        tree.nodes[0].kind = "ts.stack".into();
        let converted = convert(answer(Some(tree), None), false);
        assert!(converted.response.is_none());
        assert_eq!(converted.ui_records.len(), 1);
        assert!(
            converted.ui_records[0].contains("rows"),
            "{}",
            converted.ui_records[0]
        );
    }

    #[test]
    fn a_destructive_row_action_keeps_its_flag_without_a_repair_record() {
        let rows = vec![
            ui::item("a", "A")
                .delete(torchsnap_gadget_ui::Action::new("delete a").destructive())
                .scored(1),
            ui::item("c", "C").delete("delete c").scored(0),
        ];
        let converted = convert(answer(Some(rows_tree(rows)), None), false);

        let delete = |index: usize| {
            entries(&converted)[index]
                .actions
                .delete
                .clone()
                .expect("the row keeps its action")
        };
        assert_eq!(delete(0).command, "delete a");
        assert!(delete(0).destructive);
        assert!(!delete(1).destructive);
        assert!(
            converted.ui_records.is_empty(),
            "{:?}",
            converted.ui_records
        );
    }

    #[test]
    fn repairs_are_summed_up_in_one_record_with_the_first_cases() {
        let items: Vec<WireNode> = (0..40)
            .map(|n| WireNode {
                kind: "ts.item".into(),
                key: Some(format!("k{n}")),
                props: vec![
                    Prop::new("title", Value::Text("T".into())),
                    Prop::new("sparkle", Value::Text("x".into())),
                ],
                children: vec![],
            })
            .collect();
        let mut nodes = vec![WireNode {
            kind: "ts.results".into(),
            key: None,
            props: vec![],
            children: (1..=40).collect(),
        }];
        nodes.extend(items);
        let tree = WireTree {
            nodes,
            props: vec![],
        };
        let converted = convert(answer(Some(tree), None), false);
        assert_eq!(entries(&converted).len(), 40);
        assert_eq!(converted.ui_records.len(), 1, "{:?}", converted.ui_records);
        assert!(
            converted.ui_records[0].contains("and 24 more"),
            "{}",
            converted.ui_records[0]
        );
        assert!(
            converted.ui_records[0].contains("sparkle"),
            "{}",
            converted.ui_records[0]
        );
    }

    // ---- inline ----------------------------------------------

    #[test]
    fn an_inline_with_the_permission_is_offered_with_its_owner_and_commands() {
        let converted = convert(answer(None, Some(inline_tree("4"))), true);
        let Some(GadgetResponse::WithInline {
            inline: InlineAnswer::Offer(offer),
            results: None,
        }) = converted.response
        else {
            panic!("expected an offer, got {:?}", converted.response);
        };
        assert_eq!(offer.owner, "calc");
        assert_eq!(offer.key, "answer");
        assert_eq!(offer.title, "4");
        assert_eq!(offer.score, 900);
        assert_eq!(
            offer.actions.primary,
            Some(Action::labeled("Copy to Clipboard", "copy".to_owned()))
        );
        assert_eq!(offer.actions.copy.expect("copy").command, "copy");
    }

    /// An inline of a package picture above a note with a link.
    fn picture_inline_tree() -> WireTree {
        let content = ui::vstack::<torchsnap_gadget_ui::Never>()
            .child(ui::image(
                ui::ImageRef::asset("pic.png"),
                ui::Alt::decorative(),
            ))
            .child(ui::markdown("See [docs](https://example.com/docs)").key("note"));
        ui::inline("picture", "Picture", content)
            .scored(500)
            .encode_with(|command: &String| Ok(command.clone()))
            .expect("encodes")
    }

    fn the_offer(response: &Option<GadgetResponse>) -> &InlineOffer {
        match response {
            Some(GadgetResponse::WithInline {
                inline: InlineAnswer::Offer(offer),
                ..
            }) => offer,
            other => panic!("expected an offer, got {other:?}"),
        }
    }

    #[test]
    fn a_completed_inline_carries_its_markdown_without_link_targets_and_its_package_files() {
        let mut response = convert(answer(None, Some(picture_inline_tree())), true).response;
        let files: super::super::view_images::AssetFiles =
            std::sync::Arc::new(|path: &str, _cap: u64| Ok(path.as_bytes().to_vec()));
        let intake = super::super::view_images::ImageIntake::new(Some(files));
        let mut warnings = Vec::new();

        complete_inline(&mut response, Some(&intake), &mut warnings);

        let offer = the_offer(&response);
        assert_eq!(
            offer.images.get("pic.png").map(|bytes| &**bytes),
            Some(&b"pic.png"[..])
        );
        let note = offer.markdown.get("/note").expect("the note is parsed");
        let torchsnap_markdown::Block::Paragraph(runs) = &note.blocks[0] else {
            panic!("a paragraph: {note:?}");
        };
        assert_eq!(runs.last().map(|run| run.text.as_str()), Some("docs"));
        assert!(runs.iter().all(|run| run.link.is_none()), "{runs:?}");
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn an_inline_completed_without_an_intake_has_its_markdown_and_no_files() {
        let mut response = convert(answer(None, Some(picture_inline_tree())), true).response;
        let mut warnings = Vec::new();

        complete_inline(&mut response, None, &mut warnings);

        let offer = the_offer(&response);
        assert!(offer.images.is_empty());
        assert!(offer.markdown.contains_key("/note"));
    }

    #[test]
    fn completing_an_answer_without_an_offer_changes_nothing() {
        let mut response = convert(answer(Some(rows_tree(Vec::new())), None), true).response;
        complete_inline(&mut response, None, &mut Vec::new());
        assert!(
            matches!(&response, Some(GadgetResponse::Results(rows)) if rows.is_empty()),
            "{response:?}"
        );
    }

    #[test]
    fn an_inline_comes_next_to_the_rows_of_the_same_answer() {
        let rows = rows_tree(vec![ui::item("a", "A").scored(1)]);
        let converted = convert(answer(Some(rows), Some(inline_tree("4"))), true);
        let Some(GadgetResponse::WithInline {
            inline: InlineAnswer::Offer(_),
            results: Some(entries),
        }) = converted.response
        else {
            panic!("expected rows and an offer");
        };
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn an_inline_from_a_gadget_without_the_permission_is_dropped_and_the_rows_stay() {
        let rows = rows_tree(vec![ui::item("a", "A").scored(1)]);
        let converted = convert(answer(Some(rows), Some(inline_tree("4"))), false);
        assert!(matches!(
            converted.response,
            Some(GadgetResponse::Results(ref rows)) if rows.len() == 1
        ));
        assert_eq!(converted.ui_records.len(), 1);
        assert!(
            converted.ui_records[0].contains("inline-view"),
            "{}",
            converted.ui_records[0]
        );
    }

    #[test]
    fn an_inline_without_the_permission_and_without_rows_is_no_batch() {
        let converted = convert(answer(None, Some(inline_tree("4"))), false);
        assert!(converted.response.is_none());
        assert_eq!(converted.ui_records.len(), 1);
    }

    #[test]
    fn a_refused_inline_is_named_and_never_costs_the_rows() {
        let rows = rows_tree(vec![ui::item("a", "A").scored(1)]);
        let converted = convert(answer(Some(rows), Some(inline_tree("  "))), true);
        let Some(GadgetResponse::WithInline {
            inline: InlineAnswer::Refused(reason),
            results: Some(entries),
        }) = converted.response
        else {
            panic!(
                "expected a refusal next to the rows, got {:?}",
                converted.response
            );
        };
        assert!(reason.contains("title"), "{reason}");
        assert_eq!(entries.len(), 1);
        assert_eq!(converted.ui_records.len(), 1);
    }

    // ---- icons -----------------------------------------------

    #[test]
    fn icons_of_rows_and_inline_content_pass_the_same_gate() {
        let rows = rows_tree(vec![
            ui::item("good", "Good")
                .icon(Icon::AssetIcon("assets/a.png".into()))
                .scored(1),
            ui::item("escape", "Escape")
                .icon(Icon::AssetIcon("../escape.png".into()))
                .scored(1),
            ui::item("absolute", "Absolute")
                .icon(Icon::AssetIcon("/etc/passwd".into()))
                .scored(1),
        ]);
        let content: model::Content = ui::vstack()
            .child(ui::icon(Icon::AssetIcon("assets/b.png".into())))
            .child(ui::icon(Icon::AssetIcon("C:\\x.png".into())))
            .into();
        let inline = ui::inline::<&str>("k", "t", content)
            .scored(1)
            .encode_with(|command| Ok((*command).to_owned()))
            .expect("encodes");

        let converted = convert(answer(Some(rows), Some(inline)), true);

        assert_eq!(converted.warnings.len(), 3, "{:?}", converted.warnings);
        let Some(GadgetResponse::WithInline {
            inline: InlineAnswer::Offer(offer),
            results: Some(entries),
        }) = converted.response
        else {
            panic!("expected rows and an offer");
        };
        assert_eq!(
            entries[0].icon,
            Some(EntryIcon::AssetIcon(
                "torchsnap-gadget://localhost/calc/assets/a.png".into()
            ))
        );
        assert_eq!(entries[1].icon, None);
        assert_eq!(entries[2].icon, None);
        let torchsnap_gadget_ui::model::ValidKind::Stack { children, .. } = offer.content.kind()
        else {
            panic!("expected a stack");
        };
        let icons: Vec<&Option<EntryIcon>> = children
            .iter()
            .map(|child| match child.kind() {
                torchsnap_gadget_ui::model::ValidKind::Icon { icon, .. } => icon,
                other => panic!("expected an icon, got {other:?}"),
            })
            .collect();
        assert_eq!(
            icons[0],
            &Some(EntryIcon::AssetIcon(
                "torchsnap-gadget://localhost/calc/assets/b.png".into()
            ))
        );
        assert_eq!(icons[1], &None, "the node stays and draws no icon");
    }

    #[test]
    fn an_app_icon_goes_through_the_resolver_in_rows_and_inline_content() {
        struct Resolver;
        impl ResolveAppIcon for Resolver {
            fn resolve(&self, _: &str, identifier: &str) -> Option<String> {
                Some(format!("/cache/{identifier}.png"))
            }
        }
        let rows = rows_tree(vec![
            ui::item("a", "A")
                .icon(Icon::AppIcon("com.x".into()))
                .scored(1),
        ]);
        let inline = ui::inline::<&str>("k", "t", ui::icon(Icon::AppIcon("com.y".into())))
            .scored(1)
            .encode_with(|command| Ok((*command).to_owned()))
            .expect("encodes");
        let converted = convert_answer(
            answer(Some(rows), Some(inline)),
            "calc",
            true,
            Some(&Resolver),
        );
        assert!(converted.warnings.is_empty());
        let Some(GadgetResponse::WithInline {
            inline: InlineAnswer::Offer(offer),
            results: Some(entries),
        }) = converted.response
        else {
            panic!("expected rows and an offer");
        };
        assert_eq!(
            entries[0].icon,
            Some(EntryIcon::AssetIcon("/cache/com.x.png".into()))
        );
        assert!(matches!(
            offer.content.kind(),
            torchsnap_gadget_ui::model::ValidKind::Icon {
                icon: Some(EntryIcon::AssetIcon(path)),
                ..
            } if path == "/cache/com.y.png"
        ));
    }

    // ---- the record limiter ---------------------------------

    #[test]
    fn a_repair_record_is_allowed_once_per_second() {
        let start = Instant::now();
        let mut limiter = UiRecordLimiter::default();
        assert!(limiter.allow(start));
        assert!(!limiter.allow(start + Duration::from_millis(999)));
        assert!(limiter.allow(start + Duration::from_secs(1)));
        assert!(!limiter.allow(start + Duration::from_millis(1_500)));
    }

    // ---- time facts -----------------------------------------

    #[test]
    fn a_time_fact_reads_by_its_style_and_a_time_out_of_range_as_its_seconds() {
        // 2021-01-01 00:00:00 UTC.
        let seconds = 1_609_459_200;
        assert_eq!(time_text(seconds, TimeStyle::Date), "2021-01-01");
        assert_eq!(
            time_text(seconds, TimeStyle::DateTime),
            "2021-01-01 00:00:00 UTC"
        );
        assert_eq!(
            time_text(seconds, TimeStyle::Relative),
            "2021-01-01 00:00:00 UTC"
        );

        // chrono cannot name a day this far out, so the row keeps the number.
        for style in [TimeStyle::Date, TimeStyle::DateTime, TimeStyle::Relative] {
            assert_eq!(time_text(i64::MAX, style), i64::MAX.to_string());
            assert_eq!(time_text(i64::MIN, style), i64::MIN.to_string());
        }
    }
}
