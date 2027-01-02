// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_trees::{cached_icon, launchables_cap};
use serde_json::{Value, json};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::host_api::entry_icon::{EntryIcon, GadgetAssetPath};
use torchsnap_gadget_services::images::icons::CachedIcon;
use torchsnap_ui_kit::{Action, Icon};

use super::*;
use crate::session_types::TreeReply;
use crate::test_trees::{entries as list_of, entry, text, tree_json};
use torchsnap_gadget_services::images::icons::ResolveAppIcon;
use torchsnap_gadget_ui::Scored;
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui_host::model;

fn rows_tree(rows: Vec<Scored<&'static str>>) -> TreeJson {
    model::encode_results(&rows, |command| Ok((*command).to_owned())).tree
}

/// An inline keyed `answer` around `content`.
fn inline_of(title: &str, content: Value) -> TreeJson {
    tree_json(&json!({
        "key": "answer", "title": title, "score": 900,
        "actions": {
            "primary": { "label": "Copy to Clipboard", "command": "copy" },
            "copy": { "command": "copy" }
        },
        "content": content
    }))
}

fn inline_tree(title: &str) -> TreeJson {
    inline_of(title, text("4"))
}

fn answer(results: Option<TreeJson>, inline: Option<TreeJson>) -> SearchAnswer {
    SearchAnswer { results, inline }
}

fn grants<'a>(gadget: &'a GadgetId, apps: Option<&'a dyn ResolveAppIcon>) -> IconGrants<'a> {
    IconGrants {
        gadget,
        launchables: None,
        app_icons: apps,
        favicons: false,
    }
}

fn convert(answer: SearchAnswer, permitted: bool) -> Converted {
    convert_answer(answer, &grants(&gid("calc"), None), permitted)
}

fn entries(converted: &Converted) -> &[ScoredEntry] {
    let response = &converted.response;
    response
        .results
        .as_deref()
        .unwrap_or_else(|| panic!("expected rows, got {response:?}"))
}

/// Expects an answer with no rows and no inline view.
fn assert_says_nothing(converted: &Converted) {
    assert!(
        matches!(
            converted.response,
            GadgetResponse {
                inline: None,
                results: None
            }
        ),
        "{:?}",
        converted.response
    );
}

// ---- rows ------------------------------------------------

#[test]
fn rows_become_entries_with_every_field_and_the_commands_untouched() {
    let rows = vec![
        ui::item("b", "Beta")
            .subtitle("Second")
            .icon(Icon::Hero("bolt".into()))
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
    assert_eq!(entries[0].icon, Some(EntryIcon::Hero("bolt".into())));
    assert_eq!(entries[0].score, 900);
    assert_eq!(entries[0].title_positions.0, vec![0, 2]);
    assert_eq!(entries[0].subtitle_positions.0, vec![1]);
    assert_eq!(
        entries[0].actions.primary,
        Some(Action::labeled("Open", "open-b".to_owned()))
    );
    assert_eq!(
        entries[0].actions.copy,
        Some(Action::new("copy-b".to_owned()))
    );
    assert_eq!(entries[1].id, "a");
    assert_eq!(entries[1].actions.iter().count(), 0);
}

#[test]
fn an_empty_rows_tree_is_an_empty_batch_that_evicts() {
    let converted = convert(answer(Some(rows_tree(vec![])), None), false);
    assert!(matches!(
        converted.response,
        GadgetResponse { inline: None, results: Some(ref rows) } if rows.is_empty()
    ));
}

#[test]
fn no_rows_and_no_inline_is_an_answer_without_either() {
    let converted = convert(answer(None, None), false);
    assert_says_nothing(&converted);
    assert!(converted.ui_records.is_empty());
}

#[test]
fn a_gadget_with_the_inline_permission_that_sends_nothing_takes_its_inline_back() {
    let converted = convert(answer(None, None), true);
    assert_says_nothing(&converted);
}

#[test]
fn a_rows_tree_the_validator_refuses_counts_as_no_rows_and_is_recorded() {
    let tree = TreeJson::from_json(
        rows_tree(vec![ui::item("a", "A").scored(1)])
            .as_str()
            .replace("\"key\"", "\"kee\""),
    );
    let converted = convert(answer(Some(tree), None), false);
    assert_says_nothing(&converted);
    assert_eq!(converted.ui_records.len(), 1);
    assert!(
        converted.ui_records[0].contains("rows"),
        "{}",
        converted.ui_records[0]
    );
}

#[test]
fn a_destructive_row_action_keeps_its_flag_without_a_record() {
    let rows = vec![
        ui::item("a", "A")
            .delete(torchsnap_ui_kit::Action::new("delete a").destructive())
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
fn one_row_that_breaks_a_rule_refuses_every_row_and_the_record_names_it() {
    let rows = [
        r#"{"item":{"key":"first","title":"T"}}"#,
        r#"{"item":{"key":"same","title":"T"}}"#,
        r#"{"item":{"key":"same","title":"again"}}"#,
    ];
    let tree = TreeJson::from_json(format!(r#"{{"items":[{}]}}"#, rows.join(",")));
    let converted = convert(answer(Some(tree), None), false);
    assert_says_nothing(&converted);
    assert_eq!(converted.ui_records.len(), 1, "{:?}", converted.ui_records);
    assert!(
        converted.ui_records[0].starts_with("refused the rows tree: /same: "),
        "{}",
        converted.ui_records[0]
    );
}

#[test]
fn a_row_text_that_is_no_line_refuses_the_rows_with_its_path() {
    let tree =
        TreeJson::from_json(r#"{"items":[{"item":{"key":"a","title":"x\u0007y"}}]}"#.to_owned());
    let converted = convert(answer(Some(tree), None), false);
    assert_says_nothing(&converted);
    assert_eq!(converted.ui_records.len(), 1);
    assert!(
        converted.ui_records[0].contains("results.items[0].item.title"),
        "{}",
        converted.ui_records[0]
    );
}

// ---- inline ----------------------------------------------

/// The launcher runs the actions of an inline view without a question, so
/// the gadget's author hears that the flag has no effect.
#[test]
fn a_destructive_action_of_an_inline_view_leaves_a_record() {
    let tree = tree_json(&json!({
        "key": "answer", "title": "4", "score": 900,
        "actions": {
            "primary": { "label": "Empty", "command": "empty", "destructive": true },
            "copy": { "command": "copy" },
            "delete": { "command": "delete", "destructive": true }
        },
        "content": text("4")
    }));

    let converted = convert(answer(None, Some(tree)), true);

    assert!(
        matches!(converted.response.inline, Some(InlineAnswer::Offer(_))),
        "the view is still offered"
    );
    assert_eq!(
        converted.ui_records,
        ["the inline view's actions run without a confirmation: \
          `destructive` has no effect on `primary`, `delete`"]
    );
}

#[test]
fn an_inline_with_the_permission_is_offered_with_its_owner_and_commands() {
    let converted = convert(answer(None, Some(inline_tree("4"))), true);
    let GadgetResponse {
        inline: Some(InlineAnswer::Offer(offer)),
        results: None,
    } = converted.response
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
fn picture_inline_tree() -> TreeJson {
    inline_of(
        "Picture",
        json!({ "div": { "children": [
            { "image": { "source": { "asset": "pic.png" }, "alt": "decorative" } },
            { "div": { "key": "note", "children": [
                { "markdown": { "source": "See [docs](https://example.com/docs)" } }
            ] } }
        ] } }),
    )
}

fn the_offer(response: &GadgetResponse) -> &InlineOffer {
    match &response.inline {
        Some(InlineAnswer::Offer(offer)) => offer,
        other => panic!("expected an offer, got {other:?}"),
    }
}

#[test]
fn a_completed_inline_carries_its_markdown_without_link_targets_and_its_package_files() {
    let mut response = convert(answer(None, Some(picture_inline_tree())), true).response;
    let files: super::super::view_images::AssetFiles =
        std::sync::Arc::new(|path: &str, _cap: u64| Ok(path.as_bytes().to_vec()));
    let intake = super::super::view_images::ImageIntake::new(Some(files), None);
    let mut warnings = Vec::new();

    complete_inline(&mut response, Some(&intake), &mut warnings);

    let offer = the_offer(&response);
    assert_eq!(
        offer
            .images
            .get(&torchsnap_gadget_services::host_api::views::ImageSource::Asset("pic.png".into()))
            .and_then(torchsnap_gadget_services::host_api::views::Picture::held)
            .map(|bytes| &**bytes),
        Some(&b"pic.png"[..])
    );
    let note = offer
        .markdown
        .get("/#0/note/#0")
        .expect("the note is parsed");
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
    assert!(offer.markdown.contains_key("/#0/note/#0"));
}

#[test]
fn completing_an_answer_without_an_offer_changes_nothing() {
    let mut response = convert(answer(Some(rows_tree(Vec::new())), None), true).response;
    complete_inline(&mut response, None, &mut Vec::new());
    assert!(
        matches!(&response, GadgetResponse { inline: None, results: Some(rows) } if rows.is_empty()),
        "{response:?}"
    );
}

#[test]
fn an_inline_comes_next_to_the_rows_of_the_same_answer() {
    let rows = rows_tree(vec![ui::item("a", "A").scored(1)]);
    let converted = convert(answer(Some(rows), Some(inline_tree("4"))), true);
    let GadgetResponse {
        inline: Some(InlineAnswer::Offer(_)),
        results: Some(entries),
    } = converted.response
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
        GadgetResponse { inline: None, results: Some(ref rows) } if rows.len() == 1
    ));
    assert_eq!(converted.ui_records.len(), 1);
    assert!(
        converted.ui_records[0].contains("inline-view"),
        "{}",
        converted.ui_records[0]
    );
}

#[test]
fn an_inline_without_the_permission_and_without_rows_leaves_an_answer_without_either() {
    let converted = convert(answer(None, Some(inline_tree("4"))), false);
    assert_says_nothing(&converted);
    assert_eq!(converted.ui_records.len(), 1);
}

#[test]
fn a_refused_inline_is_named_and_never_costs_the_rows() {
    let rows = rows_tree(vec![ui::item("a", "A").scored(1)]);
    let converted = convert(answer(Some(rows), Some(inline_tree("  "))), true);
    let GadgetResponse {
        inline: Some(InlineAnswer::Refused(reason)),
        results: Some(entries),
    } = converted.response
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
            .icon(Icon::Asset("assets/a.png".into()))
            .scored(1),
        ui::item("escape", "Escape")
            .icon(Icon::Asset("../escape.png".into()))
            .scored(1),
        ui::item("absolute", "Absolute")
            .icon(Icon::Asset("/etc/passwd".into()))
            .scored(1),
    ]);
    let inline = inline_of(
        "t",
        json!({ "div": { "children": [
            { "icon": { "icon": { "asset": "assets/b.png" } } },
            { "icon": { "icon": { "asset": "C:\\x.png" } } }
        ] } }),
    );

    let converted = convert(answer(Some(rows), Some(inline)), true);

    assert_eq!(converted.warnings.len(), 3, "{:?}", converted.warnings);
    let GadgetResponse {
        inline: Some(InlineAnswer::Offer(offer)),
        results: Some(entries),
    } = converted.response
    else {
        panic!("expected rows and an offer");
    };
    assert_eq!(entries[0].icon, Some(calc_file("assets/a.png")));
    assert_eq!(entries[1].icon, None);
    assert_eq!(entries[2].icon, None);
    assert_eq!(
        offer.icons.get(&Icon::Asset("assets/b.png".into())),
        Some(&calc_file("assets/b.png"))
    );
    assert_eq!(
        offer.icons.get(&Icon::Asset("C:\\x.png".into())),
        None,
        "the node stays and draws no icon"
    );
}

#[test]
fn an_inline_view_draws_no_launchable_icon_though_the_rows_of_its_gadget_do() {
    let gadget = gid("calc");
    let cap = launchables_cap();
    let granted = IconGrants {
        launchables: Some(&cap),
        ..grants(&gadget, None)
    };
    let known = Icon::Launchable(torchsnap_ui_kit::LaunchableIcon::new("known"));
    let rows = rows_tree(vec![ui::item("row", "Row").icon(known.clone()).scored(1)]);
    let inline = inline_of(
        "t",
        json!({ "icon": { "icon": { "launchable": "known" } } }),
    );

    let converted = convert_answer(answer(Some(rows), Some(inline)), &granted, true);

    assert_eq!(converted.warnings.len(), 1, "{:?}", converted.warnings);
    let GadgetResponse {
        inline: Some(InlineAnswer::Offer(offer)),
        results: Some(entries),
    } = converted.response
    else {
        panic!("expected rows and an offer");
    };
    assert_eq!(entries[0].icon, Some(EntryIcon::Hero("cog-6-tooth".into())));
    assert_eq!(offer.icons.get(&known), None);
}

#[test]
fn an_app_icon_goes_through_the_resolver_in_rows_and_inline_content() {
    struct Resolver(tempfile::TempDir);
    impl ResolveAppIcon for Resolver {
        fn resolve(&self, _: &GadgetId, identifier: &str) -> Option<CachedIcon> {
            Some(cached_icon(self.0.path(), identifier))
        }
    }
    let resolver = Resolver(tempfile::tempdir().expect("a temp dir"));
    let cached = |identifier| EntryIcon::Cached(cached_icon(resolver.0.path(), identifier));
    let rows = rows_tree(vec![
        ui::item("a", "A").icon(Icon::App("com.x".into())).scored(1),
    ]);
    let inline = inline_of("t", json!({ "icon": { "icon": { "app": "com.y" } } }));
    let converted = convert_answer(
        answer(Some(rows), Some(inline)),
        &grants(&gid("calc"), Some(&resolver)),
        true,
    );
    assert!(converted.warnings.is_empty());
    let GadgetResponse {
        inline: Some(InlineAnswer::Offer(offer)),
        results: Some(entries),
    } = converted.response
    else {
        panic!("expected rows and an offer");
    };
    assert_eq!(entries[0].icon, Some(cached("com.x")));
    assert_eq!(
        offer.icons.get(&Icon::App("com.y".into())),
        Some(&cached("com.y"))
    );
}

/// The file at `path` of the package of the `calc` gadget.
fn calc_file(path: &str) -> EntryIcon {
    EntryIcon::GadgetFile {
        gadget: gid("calc"),
        path: GadgetAssetPath::parse(path).expect("a path inside the package"),
    }
}

// ---- views -----------------------------------------------

fn take_view(tree: &Value) -> ConvertedView {
    take_view_as(tree, Root::View)
}

fn take_view_as(tree: &Value, root: Root) -> ConvertedView {
    let intake = crate::view_markdown::MarkdownIntake::default();
    let mut markdown = |nodes: &[(String, &str)]| {
        intake.take(
            torchsnap_gadget_services::host_api::views::SessionId(1),
            nodes,
            &mut Vec::new(),
        )
    };
    convert_view(
        &tree_json(tree),
        root,
        &grants(&gid("calc"), None),
        &mut markdown,
    )
}

#[test]
fn a_view_s_tables_are_taken_by_path_from_its_tree() {
    let converted = take_view(&json!({ "div": { "children": [
        { "div": { "key": "pane", "children": [list_of("rows", 100, 40, 2)] } },
        { "markdown": { "source": "[a](https://example.com/a)" } },
        { "image": { "source": { "key": "chart" }, "alt": "decorative" } },
        { "icon": { "icon": { "asset": "assets/i.png" } } },
        { "overlay": { "label": "Sure?", "dismiss": "cancel", "child": entry("ok") } }
    ] } }));

    assert!(
        converted.ui_records.is_empty(),
        "{:?}",
        converted.ui_records
    );
    let TreeReply::Valid(view) = converted.tree else {
        panic!("the view is taken");
    };
    let (action, row) = view
        .actions
        .action("/#0/pane/rows/rows41", torchsnap_ui_kit::Slot::Primary)
        .expect("a row's action");
    assert_eq!(action.command, "open:rows41");
    assert!(row.item, "a row's key names an item");
    let (_, ok) = view
        .actions
        .action("/#0/#4/ok", torchsnap_ui_kit::Slot::Primary)
        .expect("the overlay's action");
    assert!(!ok.item);
    assert_eq!(view.actions.dismiss("/#0/#4"), Some("cancel"));
    assert_eq!(
        view.actions
            .link("/#0/#1", 0)
            .map(torchsnap_gadget_ui::link::ValidLink::url),
        Some("https://example.com/a")
    );
    assert!(view.markdown.contains_key("/#0/#1"));
    assert!(
        view.images
            .contains(&torchsnap_ui_kit::primitives::ImageSource::Key(
                "chart".into()
            ))
    );
    assert_eq!(
        view.icons.get(&Icon::Asset("assets/i.png".into())),
        Some(&calc_file("assets/i.png"))
    );
    let rows = view
        .collection("pane/rows")
        .expect("the list by its key path");
    assert_eq!(
        (rows.path.as_str(), rows.total, rows.offset, rows.sent),
        ("/#0/pane/rows", 100, 40, 2)
    );
}

#[test]
fn a_refused_view_tree_is_named_in_one_record() {
    let converted = take_view(&json!({ "div": { "children": [
        list_of("rows", 1, 0, 1),
        list_of("rows", 1, 0, 1)
    ] } }));
    let TreeReply::Refused(reason) = converted.tree else {
        panic!("two lists under one key path are refused");
    };
    assert_eq!(converted.ui_records.len(), 1);
    assert!(
        converted.ui_records[0].contains(&reason),
        "{:?}",
        converted.ui_records
    );
}

#[test]
fn a_settings_view_s_tree_is_checked_as_a_settings_view() {
    let rows = list_of("rows", 100, 40, 2);
    let launcher = take_view_as(&rows, Root::View);
    assert!(matches!(launcher.tree, TreeReply::Valid(_)));

    let settings = take_view_as(&rows, Root::SettingsView);
    let TreeReply::Refused(reason) = settings.tree else {
        panic!("a page has no room for a list");
    };
    assert!(
        reason.contains("a virtual list in a settings page's view"),
        "{reason}"
    );
    assert_eq!(settings.ui_records.len(), 1);
}
