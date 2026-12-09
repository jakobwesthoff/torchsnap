// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn actions() -> ViewActions {
    let mut actionables = HashMap::new();
    actionables.insert(
        "/#0/row".to_owned(),
        ActionableEntry {
            key: "row".into(),
            label: torchsnap_ui_kit::text::Line::sanitized("Row"),
            actions: Actions::new().primary("Open", "open:row".to_owned()),
            item: true,
            disabled: false,
            query_preview: None,
        },
    );
    ViewActions {
        actionables,
        overlay: Some(OverlayEntry {
            path: "/#0/#1".into(),
            dismiss: Some("cancel".into()),
            escape_label: None,
        }),
        links: HashMap::new(),
    }
}

#[test]
fn an_action_is_found_by_its_actionable_s_path_and_slot() {
    let actions = actions();
    let (action, entry) = actions
        .action("/#0/row", Slot::Primary)
        .expect("the primary action");
    assert_eq!(action.command, "open:row");
    assert!(entry.item);
    assert!(actions.action("/#0/row", Slot::Copy).is_none());
    assert!(actions.action("/#0/other", Slot::Primary).is_none());
}

#[test]
fn the_dismiss_command_answers_only_at_the_overlay_s_path() {
    let actions = actions();
    assert_eq!(actions.dismiss("/#0/#1"), Some("cancel"));
    assert_eq!(actions.dismiss("/#0/row"), None);
}

#[test]
fn from_checked_derives_the_tables_and_asks_for_markdown_and_icons() {
    use torchsnap_ui_kit::components::{List, ListEntry, list, list_entry};
    use torchsnap_ui_kit::primitives::{DivProps, MarkdownProps};
    use torchsnap_ui_kit::text::{Block, Line};

    let row = list_entry(ListEntry {
        icon: Some(Icon::DataUrl("data:image/png;base64,AA==".into())),
        actions: Actions::new().primary("Open", "open:a".to_owned()),
        ..ListEntry::new("a", Line::sanitized("A"))
    });
    let notes = Primitive::from(DivProps {
        key: Some("notes".into()),
        children: vec![Primitive::from(MarkdownProps {
            source: Block::sanitized("[docs](https://example.com)"),
        })],
        ..DivProps::default()
    });
    let tree = Primitive::from(DivProps {
        children: vec![
            list(List::new("rows", Line::sanitized("Rows"), vec![row])),
            notes,
        ],
        ..DivProps::default()
    });

    let mut asked_markdown = Vec::new();
    let mut asked_icons = Vec::new();
    let view = ViewTree::from_checked(
        tree,
        |sources| {
            asked_markdown = sources
                .iter()
                .map(|(path, source)| (path.clone(), (*source).to_owned()))
                .collect();
            ParsedMarkdown::default()
        },
        |icons| {
            asked_icons = icons.iter().map(|icon| (*icon).clone()).collect();
            HashMap::new()
        },
    );

    assert_eq!(
        asked_markdown,
        [(
            "/#0/notes/#0".to_owned(),
            "[docs](https://example.com)".to_owned()
        )]
    );
    assert_eq!(
        asked_icons,
        [Icon::DataUrl("data:image/png;base64,AA==".into())]
    );
    let (action, entry) = view
        .actions
        .action("/#0/rows/a", Slot::Primary)
        .expect("the row's primary action");
    assert_eq!((action.command.as_str(), entry.item), ("open:a", true));
    let rows = view.collection("rows").expect("the list");
    assert_eq!((rows.path.as_str(), rows.sent), ("/#0/rows", 1));
}

/// The overlay `from_checked` finds in a tree of a line of text and `overlay`.
fn overlay_of(overlay: Primitive<String>) -> OverlayEntry {
    use torchsnap_ui_kit::primitives::{DivProps, TextProps};
    let tree = Primitive::from(DivProps {
        children: vec![Primitive::from(TextProps::default()), overlay],
        ..DivProps::default()
    });
    ViewTree::from_checked(tree, |_| ParsedMarkdown::default(), |_| HashMap::new())
        .actions
        .overlay
        .clone()
        .expect("the tree has an overlay")
}

/// A kit dialog that asks before a draft is thrown away: Discard sends
/// `discard`, and with `cancel` a button labelled so sends `keep`.
fn discard_dialog(cancel: Option<&str>) -> Primitive<String> {
    use torchsnap_ui_kit::components::{Dialog, DialogAction, dialog};
    use torchsnap_ui_kit::text::Line;
    dialog(Dialog {
        key: "discard".into(),
        tone: torchsnap_ui_kit::tokens::Scale::Danger,
        icon: None,
        title: Line::sanitized("Discard this draft?"),
        message: None,
        confirm: DialogAction {
            label: Line::sanitized("Discard"),
            message: "discard".to_owned(),
        },
        cancel: cancel.map(|label| DialogAction {
            label: Line::sanitized(label),
            message: "keep".to_owned(),
        }),
    })
}

#[test]
fn escape_answers_as_the_overlays_first_button_that_runs_its_dismiss_command() {
    let asking = overlay_of(discard_dialog(Some("Keep Editing")));
    assert_eq!(asking.path, "/#0/#1");
    assert_eq!(asking.dismiss.as_deref(), Some("keep"));
    assert_eq!(
        asking.escape_label.as_ref().map(|label| label.as_str()),
        Some("Keep Editing")
    );

    // Without a cancel button Escape sends the confirm button's message.
    let informing = overlay_of(discard_dialog(None));
    assert_eq!(
        informing.escape_label.as_ref().map(|label| label.as_str()),
        Some("Discard")
    );
}

#[test]
fn an_overlay_whose_buttons_run_other_commands_has_no_escape_label() {
    use torchsnap_ui_kit::components::{Button, button};
    use torchsnap_ui_kit::primitives::OverlayProps;
    use torchsnap_ui_kit::text::Line;
    let rename = |dismiss: Option<&str>| {
        Primitive::from(OverlayProps {
            label: Line::sanitized("Rename"),
            dismiss: dismiss.map(str::to_owned),
            child: button(Button::new(
                "ok",
                Line::sanitized("OK"),
                Actions::new().primary("OK", "rename".to_owned()),
            )),
        })
    };
    assert_eq!(overlay_of(rename(Some("close"))).escape_label, None);
    assert_eq!(overlay_of(rename(None)).escape_label, None);
}

/// A disabled button stays in the table, so the footer can name it, but
/// nothing of it runs: not Return, not a slot key, not an activation the
/// host is asked for (F21).
#[test]
fn a_disabled_actionable_runs_none_of_its_actions() {
    use torchsnap_ui_kit::components::{Button, button};
    use torchsnap_ui_kit::primitives::DivProps;
    use torchsnap_ui_kit::text::Line;
    let save = |key: &str, disabled: bool| {
        let mut save = button(Button::new(
            key,
            Line::sanitized("Save"),
            Actions::new()
                .primary("Save", format!("save {key}"))
                .copy(format!("copy {key}")),
        ));
        if let Primitive::Actionable(props) = &mut save {
            props.disabled = disabled;
        }
        save
    };
    let tree = Primitive::from(DivProps {
        children: vec![save("on", false), save("off", true)],
        ..DivProps::default()
    });
    let view = ViewTree::from_checked(tree, |_| ParsedMarkdown::default(), |_| HashMap::new());

    assert!(view.actions.action("/#0/on", Slot::Primary).is_some());
    let off = view
        .actions
        .actionables
        .get("/#0/off")
        .expect("the disabled button is in the table");
    assert!(off.disabled);
    assert!(view.actions.action("/#0/off", Slot::Primary).is_none());
    assert!(view.actions.action("/#0/off", Slot::Copy).is_none());
}

#[test]
fn the_table_keeps_an_actionables_query_preview() {
    use torchsnap_ui_kit::components::{ListEntry, list_entry};
    use torchsnap_ui_kit::primitives::DivProps;
    use torchsnap_ui_kit::text::Line;
    let row = |key: &str, preview: Option<&str>| {
        list_entry(ListEntry {
            query_preview: preview.map(Line::sanitized),
            ..ListEntry::new(key, Line::sanitized(key))
        })
    };
    let tree = Primitive::from(DivProps {
        children: vec![row("live", None), row("old", Some("12*7"))],
        ..DivProps::default()
    });
    let view = ViewTree::from_checked(tree, |_| ParsedMarkdown::default(), |_| HashMap::new());

    let preview = |path: &str| {
        view.actions
            .actionables
            .get(path)
            .expect("the row is in the table")
            .query_preview
            .as_ref()
            .map(|line| line.as_str().to_owned())
    };
    assert_eq!(preview("/#0/live"), None);
    assert_eq!(preview("/#0/old"), Some("12*7".to_owned()));
}
