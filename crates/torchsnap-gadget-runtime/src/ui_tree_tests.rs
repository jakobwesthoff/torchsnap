// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_ui::Scored;
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::wire::{WireNode, WireTree};
use torchsnap_gadget_ui::{Prop, Value};
use torchsnap_gadget_ui_host::model;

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

#[test]
fn the_highlights_of_an_inline_text_leave_the_gate_as_char_indices() {
    // The wire counts UTF-16 units; the emoji takes two of them but one char.
    let content =
        ui::vstack::<torchsnap_gadget_ui::Never>().child(ui::text("🙂ab").highlights(vec![2, 3]));
    let tree = ui::inline("answer", "4", content)
        .primary("Copy to Clipboard", "copy")
        .encode_with(|command| Ok((*command).to_owned()))
        .expect("encodes");

    let converted = convert(answer(None, Some(tree)), true);

    let Some(GadgetResponse::WithInline {
        inline: InlineAnswer::Offer(offer),
        ..
    }) = converted.response
    else {
        panic!("expected an offer, got {:?}", converted.response);
    };
    let model::ValidKind::Stack { children, .. } = offer.content.kind() else {
        panic!("the root stays a stack");
    };
    let model::ValidKind::Text { highlights, .. } = children[0].kind() else {
        panic!("the child stays a text");
    };
    assert_eq!(highlights, &[1, 2]);
}

fn first_highlights(node: &model::ValidNode<EntryIcon>) -> Option<&[u32]> {
    match node.kind() {
        model::ValidKind::Text { highlights, .. } => Some(highlights),
        model::ValidKind::Stack { children, .. } => children.iter().find_map(first_highlights),
        _ => None,
    }
}

#[test]
fn the_highlights_of_a_view_text_leave_the_gate_as_char_indices() {
    let node: ui::Node<torchsnap_gadget_ui::Never> = ui::vstack::<torchsnap_gadget_ui::Never>()
        .child(ui::text("🙂ab").highlights(vec![2, 3]))
        .into();

    let converted = convert_view(&node.encode(), "calc", None);

    let torchsnap_host_api::views::TreeReply::Valid(view) = converted.tree else {
        panic!("the view is valid: {:?}", converted.ui_records);
    };
    let highlights = view
        .header()
        .iter()
        .find_map(first_highlights)
        .expect("the view holds a text");
    assert_eq!(highlights, &[1, 2]);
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
    let torchsnap_gadget_ui_host::model::ValidKind::Stack { children, .. } = offer.content.kind()
    else {
        panic!("expected a stack");
    };
    let icons: Vec<&Option<EntryIcon>> = children
        .iter()
        .map(|child| match child.kind() {
            torchsnap_gadget_ui_host::model::ValidKind::Icon { icon, .. } => icon,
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
        torchsnap_gadget_ui_host::model::ValidKind::Icon {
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
