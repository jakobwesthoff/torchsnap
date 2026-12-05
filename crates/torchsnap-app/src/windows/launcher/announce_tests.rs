// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_ui_host::ValidateContent as _;
use torchsnap_gadget_ui_host::model::Icons;

#[test]
fn a_views_announcement_is_cut_to_160_characters() {
    let long = "ä".repeat(200);
    let cut = view_sentence(&long);
    assert_eq!(cut.chars().count(), 160);
    assert!(cut.ends_with('…'));
    assert_eq!(view_sentence("Syncing"), "Syncing");
}

#[test]
fn a_views_announcement_is_a_polite_live_value_that_stays_in_the_tree() {
    let speech = view_speech("Syncing");
    assert_eq!(speech.role, Role::Status);
    assert_eq!(speech.value.as_deref(), Some("Syncing"));
    assert!(speech.live);
    assert!(!speech.hidden);
}

fn entry(title: &str, subtitle: Option<&str>) -> SourcedEntry {
    SourcedEntry {
        source: "apps".to_owned(),
        id: title.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.map(str::to_owned),
        icon: None,
        score: 0,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: Vec::new(),
    }
}

#[test]
fn the_selected_entry_is_the_active_option_with_its_position() {
    let entries = [entry("Safari", Some("Web browser")), entry("Mail", None)];
    let safari = active_option(&entries, None, false, 0).expect("an entry is selected");
    assert_eq!(safari.label, "Safari, Web browser");
    assert_eq!((safari.position, safari.size), (1, 2));
    let mail = active_option(&entries, None, false, 1).expect("an entry is selected");
    assert_eq!(mail.label, "Mail");
    assert_eq!((mail.position, mail.size), (2, 2));
    assert_ne!(safari.key, mail.key, "each result is a node of its own");
}

#[test]
fn the_same_title_from_two_sources_is_two_options() {
    let mut other = entry("Safari", None);
    other.source = "bookmarks".to_owned();
    let entries = [entry("Safari", None), other];
    assert_ne!(
        active_option(&entries, None, false, 0).map(|option| option.key),
        active_option(&entries, None, false, 1).map(|option| option.key)
    );
}

#[test]
fn nothing_listed_has_no_active_option() {
    assert_eq!(active_option(&[], None, false, 0), None);
}

fn calculator() -> InlineView {
    use torchsnap_gadget_ui::ui;
    use torchsnap_gadget_ui_host::model;
    InlineView {
        owner: "apps".into(),
        key: "Safari".into(),
        serial: 1,
        title: "4".into(),
        score: 1000,
        actions: Vec::new(),
        content: model::Content::from(ui::text("2+2").caption().muted())
            .validate_resolving(&mut Icons::new(|_| None))
            .expect("the content is valid")
            .value,
        refreshed: false,
        markdown: Default::default(),
        images: Default::default(),
    }
}

#[test]
fn the_selected_inline_view_is_the_first_option_of_the_list() {
    let entries = [entry("Safari", None), entry("Mail", None)];
    let view = calculator();
    let option = active_option(&entries, Some(&view), true, 0).expect("the view is selected");
    assert_eq!(option.label, "4, 2+2");
    assert_eq!((option.position, option.size), (1, 3));
}

#[test]
fn the_rows_follow_the_inline_view_in_the_list() {
    let entries = [entry("Safari", None), entry("Mail", None)];
    let view = calculator();
    let mail = active_option(&entries, Some(&view), false, 1).expect("a row is selected");
    assert_eq!(mail.label, "Mail");
    assert_eq!((mail.position, mail.size), (3, 3));
}

#[test]
fn an_inline_view_and_a_row_with_the_same_name_are_two_options() {
    // The view's owner and key spell the row's source and id.
    let entries = [entry("Safari", None)];
    let view = calculator();
    let row = active_option(&entries, Some(&view), false, 0).map(|option| option.key);
    let inline = active_option(&entries, Some(&view), true, 0).map(|option| option.key);
    assert_eq!(row.as_deref(), Some("apps/Safari"));
    assert_ne!(row, inline);
}

#[test]
fn an_inline_view_alone_has_a_list_of_one() {
    let view = calculator();
    let option = active_option(&[], Some(&view), true, 0).expect("the view is selected");
    assert_eq!((option.position, option.size), (1, 1));
}

#[test]
fn an_empty_result_for_a_query_says_so_once_the_search_finished() {
    assert_eq!(announcement(&[], false, "zzz", false), Some("No results"));
    assert_eq!(announcement(&[], false, "zzz", true), None);
}

#[test]
fn an_inline_view_without_rows_is_a_result() {
    assert_eq!(announcement(&[], true, "2+2", false), None);
}

#[test]
fn a_listed_result_is_not_announced_by_the_status() {
    let entries = [entry("Safari", None)];
    assert_eq!(announcement(&entries, false, "s", false), None);
}

#[test]
fn an_empty_field_with_nothing_listed_announces_nothing() {
    assert_eq!(announcement(&[], false, "", false), None);
}
