// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the shared view renderer: what each node says, how the list
//! is cut for a frame, and a view drawn in a test window.

use std::collections::HashMap;
use std::sync::Arc;
use torchsnap_gadget_ui::model;

use gpui::{IntoElement, TestAppContext, px};
use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::model::{ValidKind, ValidView};
use torchsnap_gadget_ui::ui::geometry::{GridGeometry, LayoutGeometry};
use torchsnap_gadget_ui::ui::layout::{HOST, ROW_HEIGHT, SECTION_HEADER_HEIGHT};
use torchsnap_gadget_ui::ui::{self, Gap, RowSize, TextStyle, Tone};
use torchsnap_gadget_ui::window::{self, WindowRequest};
use torchsnap_ui::controls::badge::Tone as BadgeTone;
use torchsnap_ui::controls::time_label::{Now, SystemClock};
use torchsnap_ui::layout::detail_pane::DetailPane;
use torchsnap_ui::list::{ListIcon, RowHeight, SectionHeader};
use torchsnap_ui::theme::{Colors, Metrics};

use super::collection::{ShownRows, ShownSection, built, geometry, shown};
use super::content::{
    FACT_CELL_GAP, FACT_CELL_WIDTH, FACT_ROW_GAP, Speech, badge_tone, fact_columns,
    facts_grid_height, speech, text_colour, text_size, tone_colour,
};
use super::*;

/// `node` as the host's validator passes a view, every message its own
/// command, built with a window that holds `count` items.
fn view_of(node: ui::Node<String>, count: u32) -> ValidView<String> {
    window::scope(
        WindowRequest {
            count,
            ..WindowRequest::default()
        },
        || {
            node.validate_view_with(|message| Ok(message.clone()))
                .expect("a valid view")
                .value
                .map_icons(&mut |icon| match icon {
                    Icon::HeroIcon(name) => Some(name),
                    _ => None,
                })
        },
    )
}

fn content_of(node: model::Content) -> ValidNode<String> {
    node.validate()
        .expect("valid content")
        .value
        .map_icons(&mut |icon| match icon {
            Icon::HeroIcon(name) => Some(name),
            _ => None,
        })
}

const NOW: Now = Now {
    unix_seconds: 1_800_000_000,
    utc_offset_seconds: 0,
};

// ----- sizes, colours, roles ---------------------------------------------

#[test]
fn tones_map_to_the_palette() {
    let palette = Colors::light();
    assert_eq!(tone_colour(Tone::Normal, &palette), palette.text_primary);
    assert_eq!(tone_colour(Tone::Muted, &palette), palette.text_secondary);
    assert_eq!(tone_colour(Tone::Accent, &palette), palette.accent);
    assert_eq!(tone_colour(Tone::Success, &palette), palette.success);
    assert_eq!(tone_colour(Tone::Warning, &palette), palette.warning);
    assert_eq!(tone_colour(Tone::Danger, &palette), palette.error);
    assert_eq!(badge_tone(Tone::Danger), BadgeTone::Error);
    assert_eq!(badge_tone(Tone::Muted), BadgeTone::Neutral);
}

#[test]
fn warning_text_reads_in_the_primary_colour_and_its_icon_stays_amber() {
    // The amber reaches 2.13:1 on the light surface, too little for text;
    // an icon keeps it, as the footer's warning line does.
    for palette in [Colors::light(), Colors::dark()] {
        assert_eq!(text_colour(Tone::Warning, &palette), palette.text_primary);
        assert_eq!(tone_colour(Tone::Warning, &palette), palette.warning);
        for tone in [
            Tone::Normal,
            Tone::Muted,
            Tone::Accent,
            Tone::Success,
            Tone::Danger,
        ] {
            assert_eq!(
                text_colour(tone, &palette),
                tone_colour(tone, &palette),
                "{tone:?}"
            );
        }
    }
}

#[test]
fn each_text_style_has_the_line_height_of_the_layout_table() {
    let metrics = Metrics::standard();
    for style in [
        TextStyle::Display,
        TextStyle::Title,
        TextStyle::Body,
        TextStyle::Mono,
        TextStyle::Caption,
    ] {
        assert_eq!(
            f32::from(text_size(style, &metrics).line_height),
            HOST.line_height(style),
            "{style:?}"
        );
    }
}

#[test]
fn each_display_node_says_what_it_is_outside_an_inline() {
    let say = |node: model::Content| speech(&content_of(node), NOW);
    assert_eq!(
        say(ui::text("Today").style(TextStyle::Title).into()),
        Speech::Heading("Today".into())
    );
    assert_eq!(say(ui::text("2+2").into()), Speech::Text("2+2".into()));
    assert_eq!(
        say(ui::badge("New").tone(Tone::Accent).into()),
        Speech::Text("New".into())
    );
    assert_eq!(
        say(ui::time(1_800_000_000).into()),
        Speech::Text(time_label::format_time(
            time_label::TimeStyle::Relative,
            1_800_000_000,
            NOW
        ))
    );
    assert_eq!(
        say(ui::facts([("Size", "4 KB")]).into()),
        Speech::Facts(vec!["Size, 4 KB".into()])
    );
    assert_eq!(
        say(ui::progress("Syncing").fraction(0.5).into()),
        Speech::Progress {
            label: "Syncing".into(),
            fraction: Some(0.5)
        }
    );
    assert_eq!(say(ui::vstack().into()), Speech::Children);
    assert_eq!(say(ui::divider().into()), Speech::Hidden);
    assert_eq!(say(ui::spacer().into()), Speech::Hidden);
    assert_eq!(
        say(ui::icon(Icon::HeroIcon("star".into())).into()),
        Speech::Hidden
    );
}

#[test]
fn an_inline_is_named_by_its_title_and_caption() {
    let content = content_of(
        ui::vstack()
            .gap(Gap::Medium)
            .child(ui::text("4").tone(Tone::Accent))
            .child(ui::text("2+2").tone(Tone::Muted))
            .into(),
    );
    assert_eq!(inline_label("4", &content), "4, 2+2");
    assert_eq!(caption(&content), Some("2+2"));
    let bare = content_of(ui::text("4").into());
    assert_eq!(inline_label("4", &bare), "4");
}

#[test]
fn an_inert_slot_is_an_option_a_reader_hears_as_an_item_not_shown_with_its_place() {
    assert_eq!(
        inert_accessible(true, 2, 40),
        Accessible::labelled(Role::ListBoxOption, "Item not shown")
            .in_set(3, 40)
            .selected(true)
    );
}

#[test]
fn the_row_heights_of_the_model_and_the_ui_crate_agree() {
    for size in [RowSize::Single, RowSize::Double, RowSize::Triple] {
        assert_eq!(row_height(size).points(), size.points(), "{size:?}");
    }
    assert_eq!(SectionHeader::HEIGHT, SECTION_HEADER_HEIGHT);
    assert_eq!(ROW_HEIGHT, RowHeight::Single.points());
}

#[test]
fn every_icon_of_a_view_is_listed_with_its_box() {
    let star = || Icon::HeroIcon("star".into());
    let node: ui::Node<String> = ui::vstack()
        .child(ui::icon(Icon::HeroIcon("head".into())).small())
        .child(
            ui::list("Notes")
                .item(
                    ui::item("a", "A")
                        .icon(star())
                        .accessory(ui::Accessory::icon(Icon::HeroIcon("tag".into()))),
                )
                .empty(ui::empty("Nothing").icon(Icon::HeroIcon("box".into()))),
        )
        .into();
    let view = view_of(node, 50);
    let icons: Vec<(String, f32)> = view_icons(&view)
        .into_iter()
        .map(|(icon, points)| (icon.clone(), points))
        .collect();
    assert_eq!(
        icons,
        [
            ("head".to_owned(), HOST.icon_small),
            ("star".to_owned(), ListIcon::SIZE),
            ("tag".to_owned(), HOST.icon_small),
            ("box".to_owned(), ListIcon::SIZE),
        ]
    );
}

// ----- the list -----------------------------------------------------------

fn notes(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("note {index}")).collect()
}

#[test]
fn a_list_shows_its_sections_with_their_titles_and_rows() {
    let today = notes(2);
    let older = vec!["old".to_owned()];
    let node: ui::Node<String> = ui::list("Notes")
        .section(
            "Today",
            &today,
            |note| note.as_str(),
            |note| ui::item(note.as_str(), note.as_str()),
        )
        .section(
            "Older",
            &older,
            |note| note.as_str(),
            |note| ui::item(note.as_str(), note.as_str()),
        )
        .into();
    let view = view_of(node, 50);
    let collection = view.collection().expect("a list");
    let shown = shown(collection, None);
    let titles: Vec<(Option<&str>, Vec<usize>)> = shown
        .iter()
        .map(|section| {
            (
                section.title.as_deref(),
                (0..section.rows.len())
                    .map(|n| section.rows.row(n, collection).index)
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        titles,
        [(Some("Today"), vec![0, 1]), (Some("Older"), vec![2])]
    );
}

#[test]
fn a_filtered_list_drops_a_section_without_matches_and_keeps_the_highlights() {
    let fruit = vec!["apple".to_owned(), "banana".to_owned()];
    let tools = vec!["hammer".to_owned()];
    let node: ui::Node<String> = ui::list("Things")
        .section(
            "Fruit",
            &fruit,
            |name| name.as_str(),
            |name| ui::item(name.as_str(), name.as_str()),
        )
        .section(
            "Tools",
            &tools,
            |name| name.as_str(),
            |name| ui::item(name.as_str(), name.as_str()),
        )
        .filter_matcher()
        .into();
    let view = view_of(node, 50);
    let collection = view.collection().expect("a list");
    let plain = view_plain(&fruit, &tools);
    let filtered = plain
        .collection()
        .expect("a list")
        .filter_by("ban")
        .expect("a matcher list");
    let shown = shown(collection, Some(&filtered));
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].title.as_deref(), Some("Fruit"));
    let first = shown[0].rows.row(0, collection);
    assert_eq!(first.index, 1);
    assert_eq!(first.title_highlights, [0, 1, 2]);
}

/// The fruit and tool list with the model's own icons, which the
/// matcher reads.
fn view_plain(fruit: &[String], tools: &[String]) -> ValidView<Icon> {
    let node: ui::Node<String> = ui::list("Things")
        .section(
            "Fruit",
            fruit,
            |name| name.as_str(),
            |name| ui::item(name.as_str(), name.as_str()),
        )
        .section(
            "Tools",
            tools,
            |name| name.as_str(),
            |name| ui::item(name.as_str(), name.as_str()),
        )
        .filter_matcher()
        .into();
    node.validate_view_with(|message| Ok(message.clone()))
        .expect("a valid view")
        .value
}

fn flat(count: usize) -> Vec<ShownSection> {
    vec![ShownSection {
        title: None,
        rows: ShownRows::Run { first: 0, count },
    }]
}

#[test]
fn a_frame_of_512_rows_builds_a_page_and_a_margin_only() {
    let geometry = geometry(&flat(512), LayoutGeometry::Rows(RowSize::Single));
    let viewport = 10.0 * ROW_HEIGHT;

    let top = built(&geometry, 0.0, viewport);
    assert_eq!(top.rows, 0..20, "the page and one page below");
    assert_eq!(top.above, 0.0);
    assert_eq!(top.below, (512 - 20) as f32 * ROW_HEIGHT);

    let middle = built(&geometry, 200.0 * ROW_HEIGHT, viewport);
    assert_eq!(middle.rows, 190..220);
    assert_eq!(middle.above, 190.0 * ROW_HEIGHT);
    assert_eq!(
        middle.above + (middle.rows.len() as f32) * ROW_HEIGHT + middle.below,
        geometry.total_height(),
        "the spacers keep the list's height"
    );
}

#[test]
fn a_built_section_start_takes_its_header_into_the_built_part() {
    let sections = vec![
        ShownSection {
            title: Some("A".into()),
            rows: flat(30).remove(0).rows,
        },
        ShownSection {
            title: Some("B".into()),
            rows: flat(30).remove(0).rows,
        },
    ];
    let geometry = geometry(&sections, LayoutGeometry::Rows(RowSize::Single));
    let first = built(&geometry, 0.0, 5.0 * ROW_HEIGHT);
    assert_eq!(first.above, 0.0, "the first header is built");

    // Scrolled to section B's first row: its header is built with it.
    let b_top = geometry.item_top(30);
    let at_b = built(&geometry, b_top + 20.0 * ROW_HEIGHT, 5.0 * ROW_HEIGHT);
    assert!(at_b.rows.start > 30);
    let down = built(&geometry, b_top - SECTION_HEADER_HEIGHT, 1.0);
    assert!(down.rows.contains(&30));
}

#[test]
fn an_empty_shown_list_builds_nothing_and_keeps_no_room() {
    let geometry = geometry(&flat(0), LayoutGeometry::Rows(RowSize::Single));
    let empty = built(&geometry, 0.0, 300.0);
    assert!(empty.rows.is_empty());
    assert_eq!(empty.above + empty.below, 0.0);
}

#[test]
fn a_frame_starting_on_a_sections_first_row_leaves_out_the_room_of_its_header() {
    let sections = vec![
        ShownSection {
            title: Some("A".into()),
            rows: flat(30).remove(0).rows,
        },
        ShownSection {
            title: Some("B".into()),
            rows: flat(30).remove(0).rows,
        },
    ];
    let geometry = geometry(&sections, LayoutGeometry::Rows(RowSize::Single));
    let b_top = geometry.item_top(30);
    // The built part starts one viewport above the scroll: here exactly at
    // B's first row, whose header stands above it.
    let at_b = built(&geometry, b_top + ROW_HEIGHT, ROW_HEIGHT);
    assert_eq!(at_b.rows.start, 30);
    assert_eq!(
        at_b.above,
        b_top - SECTION_HEADER_HEIGHT,
        "the spacer ends where the header starts"
    );

    // Inside a section no header stands between two rows.
    let inside = built(&geometry, b_top + 10.0 * ROW_HEIGHT, ROW_HEIGHT);
    assert_eq!(inside.above, geometry.item_top(inside.rows.start));
}

#[test]
fn a_cloned_grid_frame_draws_from_the_same_list_and_geometry() {
    let view = view_plain(&["apple".to_owned()], &["hammer".to_owned()]);
    let collection = view.collection().expect("a list");
    let sections = flat(2);
    let list_geometry = geometry(&sections, LayoutGeometry::Rows(RowSize::Single));
    let frame = GridFrame {
        collection,
        sections: &sections,
        geometry: &list_geometry,
        grid: GridGeometry {
            columns: 3,
            cell_width: 40.0,
            cell_height: 50.0,
        },
    };

    let copy = Clone::clone(&frame);

    assert!(std::ptr::eq(copy.collection, frame.collection));
    assert!(std::ptr::eq(copy.sections, frame.sections));
    assert!(std::ptr::eq(copy.geometry, frame.geometry));
    assert_eq!(copy.grid, frame.grid);
}

// ----- drawn ----------------------------------------------------------------

#[gpui::test]
fn a_view_draws_its_whole_list_with_spacers_and_reports_where_it_starts(cx: &mut TestAppContext) {
    cx.update(torchsnap_ui::theme::init);
    let all = notes(512);
    let view = {
        let node: ui::Node<String> = ui::vstack()
            .child(ui::text("Notes").style(TextStyle::Title))
            .child(ui::list("Notes").items(
                &all,
                |note| note.as_str(),
                |note| ui::item(note.as_str(), note.as_str()).subtitle("today"),
            ))
            .into();
        Arc::new(view_of(node, 512))
    };
    let room = 6.0 * ROW_HEIGHT;
    let measured: Arc<std::sync::Mutex<Option<SurfaceMeasure>>> = Arc::default();
    let into = Arc::clone(&measured);
    let height = torchsnap_ui::test_support::laid_out_height(cx, move || {
        let into = Arc::clone(&into);
        ViewSurface::new(
            Arc::clone(&view),
            HashMap::new(),
            Arc::new(SystemClock),
            room,
        )
        .selected(Some(SurfaceStop::Item(3)))
        .scroll(2.0 * ROW_HEIGHT)
        .on_measure(move |measure, _, _| {
            *into.lock().expect("the test lock") = Some(measure);
        })
        .into_any_element()
    });
    let measure = measured
        .lock()
        .expect("the test lock")
        .expect("the surface measured itself");
    assert!(measure.list_top > 0.0, "the heading stands above the list");
    let list = 512.0 * ROW_HEIGHT;
    assert!(
        measure.height >= list,
        "the spacers keep the whole list's height: {measure:?}"
    );
    assert!(height <= measure.height);
}

#[test]
fn a_view_announces_its_text_above_the_list_and_its_status() {
    let notes = ["milk".to_owned()];
    let node: ui::Node<String> = ui::vstack()
        .child(ui::text("Shopping").style(TextStyle::Title))
        .child(
            ui::hstack()
                .child(ui::text("2 open"))
                .child(ui::badge("Today").tone(Tone::Accent)),
        )
        .child(ui::status("Syncing"))
        .child(ui::list("Notes").items(
            &notes,
            |note| note.as_str(),
            |note| ui::item(note.as_str(), note.as_str()),
        ))
        .into();
    assert_eq!(
        announced_text(&view_of(node, 50)).as_deref(),
        Some("Shopping. 2 open. Today. Syncing")
    );

    let quiet: ui::Node<String> = ui::list("Notes")
        .items(
            &notes,
            |note| note.as_str(),
            |note| ui::item(note.as_str(), note.as_str()),
        )
        .into();
    assert_eq!(announced_text(&view_of(quiet, 50)), None);
}

#[gpui::test]
fn the_display_nodes_of_a_view_start_where_its_inline_content_and_status_line_do(
    cx: &mut TestAppContext,
) {
    cx.update(torchsnap_ui::theme::init);
    let notes = notes(3);
    let node: ui::Node<String> = ui::vstack()
        .child(
            ui::text("Type a math expression")
                .caption()
                .muted()
                .key("hint"),
        )
        .child(ui::list("Notes").items(
            &notes,
            |note| note.as_str(),
            |note| ui::item(note.as_str(), note.as_str()),
        ))
        .child(ui::text("3 notes").key("count"))
        .into();
    let view = Arc::new(view_of(node, 50));
    let (surface, cx) = torchsnap_ui::test_support::probe(cx, move || {
        ViewSurface::new(
            Arc::clone(&view),
            HashMap::new(),
            Arc::new(SystemClock),
            6.0 * ROW_HEIGHT,
        )
        .into_any_element()
    });
    let hint = cx
        .debug_bounds("view-text:/hint")
        .expect("the hint above the list is drawn");
    let count = cx
        .debug_bounds("view-text:/count")
        .expect("the text below the list is drawn");
    let left = |bounds: gpui::Bounds<gpui::Pixels>| f32::from(bounds.left() - surface.left());
    // The inline frame's content and the status line start 16 points in.
    assert_eq!(left(hint), 16.0);
    assert_eq!(left(count), 16.0);
    assert_eq!(
        f32::from(hint.top() - surface.top()),
        HOST.frame_padding_y,
        "the hint keeps the room an inline's content keeps from the field"
    );
}

// ----- groups and labelled icons --------------------------------------------

#[test]
fn a_group_lets_its_children_speak_and_a_labelled_icon_is_an_image() {
    let say = |node: model::Content| speech(&content_of(node), NOW);
    // Content of an inline holds no group, so a view holds this one.
    let grouped: ui::Node<String> = ui::vstack()
        .child(ui::group("Details").child(ui::text("a")))
        .into();
    let grouped = view_of(grouped, 50);
    assert_eq!(speech(&grouped.header()[0], NOW), Speech::Children);
    assert_eq!(
        say(ui::icon(Icon::HeroIcon("pin".into()))
            .label("Pinned")
            .into()),
        Speech::Image("Pinned".into())
    );
    assert_eq!(
        say(ui::icon(Icon::HeroIcon("pin".into())).into()),
        Speech::Hidden
    );
}

#[test]
fn a_labelled_accessory_icon_is_heard_and_a_decorative_one_is_not() {
    assert_eq!(
        accessory_icon_words(Some(&"Pinned".to_owned())).as_deref(),
        Some("Pinned")
    );
    assert_eq!(accessory_icon_words(None), None);
}

#[test]
fn the_group_sizes_of_the_model_and_the_ui_crate_agree() {
    use torchsnap_ui::layout::section::Section;
    assert_eq!(HOST.group_title, Section::TITLE_BLOCK_HEIGHT);
    assert_eq!(HOST.group_border, Section::BORDER);
    assert_eq!(HOST.group_hairline, Section::HAIRLINE);
}

#[gpui::test]
fn a_group_draws_its_children_in_a_titled_section(cx: &mut TestAppContext) {
    cx.update(torchsnap_ui::theme::init);
    let node: ui::Node<String> = ui::vstack()
        .child(
            ui::group("Details")
                .key("details")
                .child(ui::text("Size").key("size")),
        )
        .into();
    let view = Arc::new(view_of(node, 50));
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        ViewSurface::new(
            Arc::clone(&view),
            HashMap::new(),
            Arc::new(SystemClock),
            6.0 * ROW_HEIGHT,
        )
        .into_any_element()
    });
    let size = cx
        .debug_bounds("view-text:/details/size")
        .expect("the group's child is drawn");
    assert!(
        f32::from(size.size.height) > 0.0,
        "the child takes room: {size:?}"
    );
}

#[test]
fn the_icons_inside_a_group_are_found_for_the_icon_cache() {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::group("Details").child(ui::icon(Icon::HeroIcon("pin".into())).small()))
        .into();
    let view = view_of(node, 50);
    let icons: Vec<String> = view_icons(&view)
        .into_iter()
        .map(|(icon, _)| icon.clone())
        .collect();
    assert_eq!(icons, ["pin"]);
}

// ----- code and scroll areas --------------------------------------------------

/// `node` drawn as a view of session 1 in a probe whose room is `room`.
fn drawn_view(
    cx: &mut TestAppContext,
    node: ui::Node<String>,
    room: f32,
) -> &mut gpui::VisualTestContext {
    cx.update(torchsnap_ui::theme::init);
    let view = Arc::new(view_of(node, 50));
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        ViewSurface::new(
            Arc::clone(&view),
            HashMap::new(),
            Arc::new(SystemClock),
            room,
        )
        .session(1)
        .into_any_element()
    });
    cx
}

fn lines(count: usize) -> String {
    (0..count)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn code_and_scroll_areas_speak_for_themselves() {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::code("let x = 1;").key("code"))
        .child(ui::scroll("log", ui::text("a")))
        .into();
    let view = view_of(node, 50);
    // A view without a list or an inline is one header node, its stack.
    let ValidKind::Stack { children, .. } = view.header()[0].kind() else {
        panic!("the root stack stands whole");
    };
    assert_eq!(children.len(), 2);
    for node in children {
        assert_eq!(speech(node, NOW), Speech::Children, "{}", node.path());
    }
}

#[gpui::test]
fn code_outside_a_pane_is_as_tall_as_its_lines(cx: &mut TestAppContext) {
    let node: ui::Node<String> = ui::vstack().child(ui::code(lines(5)).key("code")).into();
    let cx = drawn_view(cx, node, 6.0 * ROW_HEIGHT);
    let code = cx
        .debug_bounds("view-code:/code")
        .expect("the code is drawn");
    assert_eq!(f32::from(code.size.height), 5.0 * 20.0);
}

#[gpui::test]
fn long_code_outside_a_pane_takes_the_room_and_scrolls_itself(cx: &mut TestAppContext) {
    let node: ui::Node<String> = ui::vstack().child(ui::code(lines(1000)).key("code")).into();
    let cx = drawn_view(cx, node, 6.0 * ROW_HEIGHT);
    let code = cx
        .debug_bounds("view-code:/code")
        .expect("the code is drawn");
    assert_eq!(f32::from(code.size.height), 6.0 * ROW_HEIGHT);
}

#[gpui::test]
fn a_scroll_area_outside_a_pane_is_as_tall_as_a_short_child(cx: &mut TestAppContext) {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::scroll("log", ui::text("one line").key("only")))
        .into();
    let cx = drawn_view(cx, node, 6.0 * ROW_HEIGHT);
    let area = cx
        .debug_bounds("view-scroll:/log")
        .expect("the scroll area is drawn");
    assert_eq!(f32::from(area.size.height), HOST.text_body);
}

/// A view of a scroll area keyed `log` with 40 lines of text, after
/// `before` texts without a key.
fn log_view(before: usize) -> Arc<ValidView<String>> {
    let texts: Vec<ui::Node<String>> = (0..40)
        .map(|line| {
            ui::text(format!("line {line}"))
                .key(format!("l{line}"))
                .into()
        })
        .collect();
    let node: ui::Node<String> = ui::vstack()
        .children((0..before).map(|index| ui::Node::from(ui::text(format!("note {index}")))))
        .child(ui::scroll("log", ui::vstack().key("lines").children(texts)))
        .into();
    Arc::new(view_of(node, 50))
}

/// Draws the view `shown` holds, for session `session`, in a room of three
/// rows; a test swaps the view or the session between frames.
fn swappable(
    cx: &mut TestAppContext,
    shown: std::rc::Rc<std::cell::RefCell<(Arc<ValidView<String>>, u64)>>,
) -> &mut gpui::VisualTestContext {
    cx.update(torchsnap_ui::theme::init);
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        let (view, session) = shown.borrow().clone();
        ViewSurface::new(
            view,
            HashMap::new(),
            Arc::new(SystemClock),
            3.0 * ROW_HEIGHT,
        )
        .session(session)
        .into_any_element()
    });
    cx
}

/// How far the scroll area `log` is scrolled: the distance its first line
/// moved up from the area's top.
fn log_scrolled(cx: &mut gpui::VisualTestContext) -> f32 {
    let area = cx
        .debug_bounds("view-scroll:/log")
        .expect("the area is drawn");
    let first = cx
        .debug_bounds("view-text:/log/lines/l0")
        .expect("the first line is laid out");
    f32::from(area.top() - first.top())
}

fn wheel_over_log(cx: &mut gpui::VisualTestContext, dy: f32) {
    let area = cx
        .debug_bounds("view-scroll:/log")
        .expect("the area is drawn");
    cx.simulate_event(gpui::ScrollEvent {
        position: area.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(dy))),
        ..Default::default()
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn a_scroll_area_keeps_its_offset_when_a_sibling_without_a_key_appears(cx: &mut TestAppContext) {
    let shown = std::rc::Rc::new(std::cell::RefCell::new((log_view(0), 1)));
    let cx = swappable(cx, std::rc::Rc::clone(&shown));
    wheel_over_log(cx, -60.0);
    let scrolled = log_scrolled(cx);
    assert!(scrolled > 0.0, "the wheel scrolled the area");

    shown.borrow_mut().0 = log_view(1);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(log_scrolled(cx), scrolled);
}

#[gpui::test]
fn another_session_of_the_same_view_starts_at_the_top(cx: &mut TestAppContext) {
    let shown = std::rc::Rc::new(std::cell::RefCell::new((log_view(0), 1)));
    let cx = swappable(cx, std::rc::Rc::clone(&shown));
    wheel_over_log(cx, -60.0);
    assert!(log_scrolled(cx) > 0.0);

    shown.borrow_mut().1 = 2;
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(log_scrolled(cx), 0.0);
}

// ----- markdown -----------------------------------------------------------------

/// A view of one markdown node keyed `notes` with `source`, drawn with
/// `documents` as the host's parse; every link it opens lands in `opened`.
fn markdown_view<'a>(
    cx: &'a mut TestAppContext,
    source: &str,
    documents: &[(&str, &str)],
    opened: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
) -> &'a mut gpui::VisualTestContext {
    cx.update(torchsnap_ui::theme::init);
    let node: ui::Node<String> = ui::vstack().child(ui::markdown(source).key("notes")).into();
    let view = Arc::new(view_of(node, 50));
    let documents: Documents = Arc::new(
        documents
            .iter()
            .map(|(path, text)| {
                (
                    (*path).to_owned(),
                    Arc::new(torchsnap_markdown::parse(text)),
                )
            })
            .collect(),
    );
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        let opened = std::rc::Rc::clone(&opened);
        ViewSurface::new(
            Arc::clone(&view),
            HashMap::new(),
            Arc::new(SystemClock),
            6.0 * ROW_HEIGHT,
        )
        .session(1)
        .markdown(Arc::clone(&documents))
        .on_link(move |path, _, _| opened.borrow_mut().push(path))
        .into_any_element()
    });
    cx
}

#[test]
fn a_markdown_node_speaks_through_its_document() {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::markdown("text").key("notes"))
        .child(ui::text("after"))
        .into();
    let view = view_of(node, 50);
    let ValidKind::Stack { children, .. } = view.header()[0].kind() else {
        panic!("the root stack stands whole");
    };
    assert_eq!(speech(&children[0], NOW), Speech::Children);
}

#[gpui::test]
fn a_markdown_node_draws_the_hosts_document_not_its_source(cx: &mut TestAppContext) {
    // The source has no heading; only the host's document does.
    let cx = markdown_view(
        cx,
        "plain text",
        &[("/notes", "# From the host")],
        std::rc::Rc::default(),
    );
    assert!(cx.debug_bounds("markdown-heading").is_some());
}

#[gpui::test]
fn a_markdown_node_without_a_parsed_document_draws_nothing(cx: &mut TestAppContext) {
    let cx = markdown_view(cx, "plain text", &[], std::rc::Rc::default());
    assert!(cx.debug_bounds("markdown-paragraph").is_none());
}

#[gpui::test]
fn a_click_on_a_link_names_it_by_its_node_and_place(cx: &mut TestAppContext) {
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    // The heading's link is #link0, the paragraph's, at its start, #link1.
    let source = "# [Top](https://example.com/top)\n\n[next](https://example.com/n) after";
    let cx = markdown_view(
        cx,
        source,
        &[("/notes", source)],
        std::rc::Rc::clone(&opened),
    );
    let paragraph = cx
        .debug_bounds("markdown-paragraph")
        .expect("the paragraph is drawn");
    cx.simulate_click(
        paragraph.origin + gpui::point(gpui::px(3.), gpui::px(4.)),
        gpui::Modifiers::default(),
    );
    assert_eq!(*opened.borrow(), ["/notes#link1"]);
}

// ----- images -------------------------------------------------------------------

/// A view of one image keyed `photo`, with `alt` when given.
fn photo_view(alt: Option<&str>) -> Arc<ValidView<String>> {
    let alt = alt.map_or_else(ui::Alt::decorative, ui::Alt::text);
    let node: ui::Node<String> = ui::vstack()
        .child(
            ui::image(ui::ImageRef::bytes("photo", vec![1u8, 2, 3]), alt)
                .fit(ui::ImageFit::Cover)
                .key("photo"),
        )
        .into();
    Arc::new(view_of(node, 50))
}

#[test]
fn an_image_with_alt_text_is_named_by_it_and_a_decorative_one_is_hidden() {
    for (alt, said) in [
        (Some("A cat"), Speech::Image("A cat".into())),
        (None, Speech::Hidden),
    ] {
        let view = photo_view(alt);
        let ValidKind::Stack { children, .. } = view.header()[0].kind() else {
            panic!("the root stack stands whole");
        };
        assert_eq!(speech(&children[0], NOW), said, "{alt:?}");
    }
}

/// The photo view drawn with `shown` as the decoded pictures; every list
/// of pictures a frame asks for lands in `asked`.
fn photo_surface(
    cx: &mut TestAppContext,
    room: f32,
    shown: std::rc::Rc<std::cell::RefCell<HashMap<ImageRequest, ShownImage>>>,
    asked: std::rc::Rc<std::cell::RefCell<Vec<Vec<ImageRequest>>>>,
) -> &mut gpui::VisualTestContext {
    cx.update(torchsnap_ui::theme::init);
    let view = photo_view(Some("A cat"));
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        let asked = std::rc::Rc::clone(&asked);
        ViewSurface::new(
            Arc::clone(&view),
            HashMap::new(),
            Arc::new(SystemClock),
            room,
        )
        .session(1)
        .images(Arc::new(shown.borrow().clone()))
        .on_images(move |requests, _, _| asked.borrow_mut().push(requests))
        .into_any_element()
    });
    next_frame(cx);
    cx
}

/// Draws the frame a refresh asked for, as the platform would.
fn next_frame(cx: &mut gpui::VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

#[gpui::test]
fn an_image_takes_a_box_of_four_by_three_at_the_full_width_and_waits_as_a_loading_box(
    cx: &mut TestAppContext,
) {
    let cx = photo_surface(cx, 600.0, std::rc::Rc::default(), std::rc::Rc::default());
    let image = cx
        .debug_bounds("view-image:/photo")
        .expect("the image is drawn");
    // The probe is 680 wide and display nodes stand 16 in from each side.
    assert_eq!(f32::from(image.size.width), 648.0);
    assert_eq!(f32::from(image.size.height), 648.0 * 3.0 / 4.0);
    assert!(cx.debug_bounds("view-image-loading:/photo").is_some());
    assert!(cx.debug_bounds("view-image-picture:/photo").is_none());
}

#[gpui::test]
fn an_image_box_is_no_taller_than_the_room(cx: &mut TestAppContext) {
    let cx = photo_surface(cx, 200.0, std::rc::Rc::default(), std::rc::Rc::default());
    let image = cx
        .debug_bounds("view-image:/photo")
        .expect("the image is drawn");
    assert_eq!(f32::from(image.size.height), 200.0);
}

#[gpui::test]
fn a_box_capped_by_the_room_keeps_its_four_by_three_shape(cx: &mut TestAppContext) {
    let cx = photo_surface(cx, 200.0, std::rc::Rc::default(), std::rc::Rc::default());
    let image = cx
        .debug_bounds("view-image:/photo")
        .expect("the image is drawn");
    assert_eq!(f32::from(image.size.height), 200.0);
    assert!((f32::from(image.size.width) - 200.0 * 4.0 / 3.0).abs() < 0.6);
}

#[gpui::test]
fn a_measured_image_asks_for_its_decode_and_draws_it_once_decoded(cx: &mut TestAppContext) {
    let shown: std::rc::Rc<std::cell::RefCell<HashMap<ImageRequest, ShownImage>>> =
        std::rc::Rc::default();
    let asked: std::rc::Rc<std::cell::RefCell<Vec<Vec<ImageRequest>>>> = std::rc::Rc::default();
    let cx = photo_surface(
        cx,
        600.0,
        std::rc::Rc::clone(&shown),
        std::rc::Rc::clone(&asked),
    );
    let scale = cx.update(|window, _| window.scale_factor());
    let wanted = ImageRequest {
        source: model::ImageSource::Key("photo".into()),
        box_px: ((648.0 * scale).ceil() as u32, (486.0 * scale).ceil() as u32),
        fit: torchsnap_ui::image::Fit::Cover,
    };
    assert_eq!(
        asked.borrow().last().map(Vec::as_slice),
        Some(std::slice::from_ref(&wanted))
    );

    let picture = Arc::new(torchsnap_ui::image::render_image_from_rgba(
        image::RgbaImage::new(4, 3),
    ));
    shown
        .borrow_mut()
        .insert(wanted, ShownImage::Ready(picture));
    cx.update(|window, _| window.refresh());
    next_frame(cx);
    assert!(cx.debug_bounds("view-image-picture:/photo").is_some());
    assert!(cx.debug_bounds("view-image-loading:/photo").is_none());
    assert!(cx.debug_bounds("view-image-placeholder:/photo").is_none());
}

/// The request the photo view makes for its picture at the probe's width.
fn photo_request(cx: &mut gpui::VisualTestContext) -> ImageRequest {
    let scale = cx.update(|window, _| window.scale_factor());
    ImageRequest {
        source: model::ImageSource::Key("photo".into()),
        box_px: ((648.0 * scale).ceil() as u32, (486.0 * scale).ceil() as u32),
        fit: torchsnap_ui::image::Fit::Cover,
    }
}

#[gpui::test]
fn a_pending_image_shows_its_loading_box_only_after_150_ms(cx: &mut TestAppContext) {
    let cx = photo_surface(cx, 600.0, std::rc::Rc::default(), std::rc::Rc::default());
    assert!(cx.debug_bounds("loading-block").is_none(), "drawn at once");
    pass(cx, BEFORE_DEBOUNCE);
    assert!(
        cx.debug_bounds("loading-block").is_none(),
        "drawn before 150 ms"
    );
    pass(cx, ONE_MS);
    let image = cx.debug_bounds("view-image:/photo").expect("the image");
    let block = cx
        .debug_bounds("loading-block")
        .expect("drawn after 150 ms");
    assert_eq!(block, image, "the loading box fills the image's box");
    assert!(cx.debug_bounds("view-image-placeholder:/photo").is_none());
}

#[gpui::test]
fn a_picture_that_arrives_in_time_never_shows_the_loading_box(cx: &mut TestAppContext) {
    let shown: std::rc::Rc<std::cell::RefCell<HashMap<ImageRequest, ShownImage>>> =
        std::rc::Rc::default();
    let cx = photo_surface(
        cx,
        600.0,
        std::rc::Rc::clone(&shown),
        std::rc::Rc::default(),
    );
    pass(cx, std::time::Duration::from_millis(100));
    let wanted = photo_request(cx);
    shown.borrow_mut().insert(wanted, decoded());
    pass(cx, ONE_MS);
    assert!(cx.debug_bounds("view-image-picture:/photo").is_some());
    pass(cx, std::time::Duration::from_millis(500));
    assert!(cx.debug_bounds("loading-block").is_none());
}

#[gpui::test]
fn a_refused_image_keeps_its_static_box_at_once_and_never_shimmers(cx: &mut TestAppContext) {
    let shown: std::rc::Rc<std::cell::RefCell<HashMap<ImageRequest, ShownImage>>> =
        std::rc::Rc::default();
    let cx = photo_surface(
        cx,
        600.0,
        std::rc::Rc::clone(&shown),
        std::rc::Rc::default(),
    );
    let wanted = photo_request(cx);
    shown.borrow_mut().insert(wanted, ShownImage::Failed);
    cx.update(|window, _| window.refresh());
    next_frame(cx);
    assert!(cx.debug_bounds("view-image-placeholder:/photo").is_some());
    pass(cx, std::time::Duration::from_millis(500));
    assert!(cx.debug_bounds("view-image-placeholder:/photo").is_some());
    assert!(cx.debug_bounds("loading-block").is_none());
    assert!(cx.debug_bounds("view-image-loading:/photo").is_none());
}

// ----- inline frames ------------------------------------------------------------

/// Inline content of a note keyed `note` above the package picture
/// `pic.png` keyed `pic`.
fn note_and_picture() -> model::Content {
    ui::vstack()
        .child(ui::markdown("the gadget's source").key("note"))
        .child(
            ui::image(
                ui::ImageRef::asset("pic.png"),
                ui::Alt::text("A red picture"),
            )
            .key("pic"),
        )
        .into()
}

/// The host's documents: `text` parsed under `path`.
fn documents_of(path: &str, text: &str) -> Documents {
    Arc::new(HashMap::from([(
        path.to_owned(),
        Arc::new(torchsnap_markdown::parse(text)),
    )]))
}

type Asked = std::rc::Rc<std::cell::RefCell<Vec<Vec<ImageRequest>>>>;
type ShownPictures = std::rc::Rc<std::cell::RefCell<HashMap<ImageRequest, ShownImage>>>;

/// The picture of `pic.png` the last frame of `asked` drew.
fn asked_picture(asked: &Asked) -> Option<ImageRequest> {
    asked.borrow().last().and_then(|requests| {
        requests
            .iter()
            .find(|request| request.source == model::ImageSource::Asset("pic.png".into()))
            .cloned()
    })
}

fn decoded() -> ShownImage {
    ShownImage::Ready(Arc::new(torchsnap_ui::image::render_image_from_rgba(
        image::RgbaImage::new(4, 3),
    )))
}

#[gpui::test]
fn an_inline_frame_draws_the_hosts_markdown_and_its_decoded_pictures(cx: &mut TestAppContext) {
    cx.update(torchsnap_ui::theme::init);
    let content = Arc::new(content_of(note_and_picture()));
    let documents = documents_of("/note", "From the host");
    let (asked, shown): (Asked, ShownPictures) = Default::default();
    let (_, cx) = torchsnap_ui::test_support::probe(cx, {
        let (asked, shown) = (asked.clone(), shown.clone());
        move || {
            let asked = asked.clone();
            InlineFrame::new(
                torchsnap_ui::a11y::Accessible::labelled(
                    torchsnap_ui::a11y::Role::ListBoxOption,
                    "Picture",
                ),
                Arc::clone(&content),
                HashMap::new(),
                Arc::new(SystemClock),
            )
            .markdown(Arc::clone(&documents))
            .images(Arc::new(shown.borrow().clone()))
            .on_images(move |requests, _, _| asked.borrow_mut().push(requests))
            .into_any_element()
        }
    });
    next_frame(cx);
    next_frame(cx);
    assert!(cx.debug_bounds("markdown-paragraph").is_some());
    let wanted = asked_picture(&asked).expect("the frame asks for its picture");
    assert!(cx.debug_bounds("view-image-loading:/pic").is_some());

    shown.borrow_mut().insert(wanted, decoded());
    cx.update(|window, _| window.refresh());
    next_frame(cx);
    assert!(cx.debug_bounds("view-image-picture:/pic").is_some());
}

#[gpui::test]
fn the_inline_of_a_view_draws_the_views_markdown_and_asks_with_its_pictures(
    cx: &mut TestAppContext,
) {
    cx.update(torchsnap_ui::theme::init);
    let node: ui::Node<String> = ui::vstack()
        .child(ui::inline("result", "Picture", note_and_picture()))
        .into();
    let view = Arc::new(view_of(node, 50));
    let ValidKind::Stack { children, .. } = view.inline().expect("an inline").content().kind()
    else {
        panic!("the content stays a stack");
    };
    let documents = documents_of(children[0].path(), "From the host");
    let picture_path = children[1].path().to_owned();
    let (asked, shown): (Asked, ShownPictures) = Default::default();
    let (_, cx) = torchsnap_ui::test_support::probe(cx, {
        let (asked, shown) = (asked.clone(), shown.clone());
        move || {
            let asked = asked.clone();
            ViewSurface::new(
                Arc::clone(&view),
                HashMap::new(),
                Arc::new(SystemClock),
                600.0,
            )
            .session(1)
            .markdown(Arc::clone(&documents))
            .images(Arc::new(shown.borrow().clone()))
            .on_images(move |requests, _, _| asked.borrow_mut().push(requests))
            .into_any_element()
        }
    });
    next_frame(cx);
    next_frame(cx);
    assert!(cx.debug_bounds("markdown-paragraph").is_some());
    let wanted = asked_picture(&asked).expect("the surface asks for the inline's picture");

    shown.borrow_mut().insert(wanted, decoded());
    cx.update(|window, _| window.refresh());
    next_frame(cx);
    // A selector is a static string; the leak is a test's few bytes.
    let selector: &'static str = format!("view-image-picture:{picture_path}").leak();
    assert!(cx.debug_bounds(selector).is_some());
}

#[gpui::test]
fn a_link_in_a_views_inline_opens_and_a_click_beside_it_runs_the_inline(cx: &mut TestAppContext) {
    cx.update(torchsnap_ui::theme::init);
    let source = "[docs](https://example.com/docs) and more";
    let node: ui::Node<String> = ui::vstack()
        .child(ui::inline(
            "result",
            "Docs",
            ui::markdown(source).key("note"),
        ))
        .into();
    let view = Arc::new(view_of(node, 50));
    let path = view
        .inline()
        .expect("an inline")
        .content()
        .path()
        .to_owned();
    let documents = documents_of(&path, source);
    let opened: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    let clicked: std::rc::Rc<std::cell::RefCell<Vec<SurfaceStop>>> = std::rc::Rc::default();
    let (_, cx) = torchsnap_ui::test_support::probe(cx, {
        let (opened, clicked) = (opened.clone(), clicked.clone());
        move || {
            let (opened, clicked) = (opened.clone(), clicked.clone());
            ViewSurface::new(
                Arc::clone(&view),
                HashMap::new(),
                Arc::new(SystemClock),
                600.0,
            )
            .session(1)
            .markdown(Arc::clone(&documents))
            .on_link(move |path, _, _| opened.borrow_mut().push(path))
            .on_click(move |stop, _, _| clicked.borrow_mut().push(stop))
            .into_any_element()
        }
    });
    next_frame(cx);
    let paragraph = cx
        .debug_bounds("markdown-paragraph")
        .expect("the inline's note is drawn");

    // The link starts the paragraph.
    cx.simulate_click(
        paragraph.origin + gpui::point(gpui::px(3.), gpui::px(4.)),
        gpui::Modifiers::default(),
    );
    assert_eq!(*opened.borrow(), [format!("{path}#link0")]);
    assert!(clicked.borrow().is_empty(), "the link click runs no action");

    let frame = cx.debug_bounds(FRAME_ID).expect("the frame is drawn");
    cx.simulate_click(
        gpui::point(
            frame.origin.x + frame.size.width - gpui::px(4.),
            frame.center().y,
        ),
        gpui::Modifiers::default(),
    );
    assert_eq!(*clicked.borrow(), [SurfaceStop::Inline]);
    assert_eq!(
        opened.borrow().len(),
        1,
        "a click beside the link opens nothing"
    );
}

// ----- split and detail ----------------------------------------------------------

/// A view of the notes `a`, `b`, `c` (none with `empty`) with the detail
/// of `for_key` beside them, under `above` lines of text.
fn notes_split(for_key: Option<&str>, above: usize, empty: bool) -> Arc<ValidView<String>> {
    let notes: Vec<&str> = if empty {
        Vec::new()
    } else {
        vec!["a", "b", "c"]
    };
    let detail = for_key.map(|key| {
        ui::detail(
            key,
            ui::vstack().key("body").children((0..40).map(|line| {
                ui::Node::from(ui::text(format!("{key} line {line}")).key(format!("l{line}")))
            })),
        )
    });
    let list = ui::list("Notes")
        .items(&notes, |note| *note, |note| ui::item(*note, *note))
        .empty(ui::empty("No notes"));
    let node: ui::Node<String> = ui::vstack()
        .children((0..above).map(|line| {
            ui::Node::from(ui::text(format!("above {line}")).key(format!("above{line}")))
        }))
        .child(ui::with_detail(list, detail))
        .into();
    Arc::new(view_of(node, 50))
}

/// A view and its selection that a test swaps between frames.
type Shown = std::rc::Rc<std::cell::RefCell<(Arc<ValidView<String>>, Option<SurfaceStop>)>>;

/// Draws the view `shown` holds with its selection, in a room of `room`;
/// a test swaps either between frames.
fn split_surface(cx: &mut TestAppContext, shown: Shown, room: f32) -> &mut gpui::VisualTestContext {
    cx.update(torchsnap_ui::theme::init);
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        let (view, selected) = shown.borrow().clone();
        ViewSurface::new(view, HashMap::new(), Arc::new(SystemClock), room)
            .session(1)
            .selected(selected)
            .into_any_element()
    });
    cx
}

fn shared<T>(value: T) -> std::rc::Rc<std::cell::RefCell<T>> {
    std::rc::Rc::new(std::cell::RefCell::new(value))
}

#[gpui::test]
fn the_list_takes_two_fifths_of_the_width_and_the_detail_the_rest(cx: &mut TestAppContext) {
    let shown = shared((notes_split(Some("a"), 0, false), Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, shown, 6.0 * ROW_HEIGHT);
    let first = cx.debug_bounds("view-split-first").expect("the list pane");
    let second = cx
        .debug_bounds("view-split-second")
        .expect("the detail pane");
    assert_eq!(f32::from(first.size.width), 272.0);
    assert_eq!(f32::from(second.size.width), 680.0 - 272.0 - 1.0);
    assert_eq!(f32::from(second.size.height), 6.0 * ROW_HEIGHT);
}

#[gpui::test]
fn a_detail_for_another_item_than_the_selected_one_shows_loading(cx: &mut TestAppContext) {
    let shown = shared((notes_split(Some("b"), 0, false), Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, shown, 6.0 * ROW_HEIGHT);
    assert!(cx.debug_bounds("view-detail-loading").is_some());
    assert!(cx.debug_bounds("view-detail-content").is_none());
}

#[gpui::test]
fn a_detail_for_the_selected_item_shows_its_content(cx: &mut TestAppContext) {
    let shown = shared((notes_split(Some("b"), 0, false), Some(SurfaceStop::Item(1))));
    let cx = split_surface(cx, shown, 6.0 * ROW_HEIGHT);
    assert!(cx.debug_bounds("view-detail-content").is_some());
    assert!(cx.debug_bounds("view-detail-loading").is_none());
}

#[gpui::test]
fn an_empty_list_shows_its_empty_state_in_the_detail_pane(cx: &mut TestAppContext) {
    let shown = shared((notes_split(None, 0, true), Some(SurfaceStop::Empty)));
    let cx = split_surface(cx, shown, 6.0 * ROW_HEIGHT);
    let second = cx
        .debug_bounds("view-split-second")
        .expect("the detail pane");
    let empty = cx.debug_bounds("view-empty").expect("the empty state");
    assert!(second.contains(&empty.center()), "{empty:?} in {second:?}");
}

#[gpui::test]
fn content_above_the_split_takes_its_height_and_the_panes_the_rest(cx: &mut TestAppContext) {
    let room = 6.0 * ROW_HEIGHT;
    let shown = shared((notes_split(Some("a"), 1, false), Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, shown, room);
    let above = cx
        .debug_bounds("view-split-above")
        .expect("the content above");
    let second = cx
        .debug_bounds("view-split-second")
        .expect("the detail pane");
    assert!(f32::from(above.size.height) > 0.0);
    assert_eq!(
        f32::from(above.size.height) + f32::from(second.size.height),
        room
    );
}

#[gpui::test]
fn content_above_taller_than_the_room_leaves_the_list_one_row(cx: &mut TestAppContext) {
    let shown = shared((
        notes_split(Some("a"), 40, false),
        Some(SurfaceStop::Item(0)),
    ));
    let cx = split_surface(cx, shown, 6.0 * ROW_HEIGHT);
    let second = cx
        .debug_bounds("view-split-second")
        .expect("the detail pane");
    assert_eq!(f32::from(second.size.height), ROW_HEIGHT);
}

#[gpui::test]
fn a_pane_of_content_of_its_own_fills_the_second_pane(cx: &mut TestAppContext) {
    let notes = ["a", "b"];
    let node: ui::Node<String> = ui::split(
        ui::Share::Half,
        ui::list("Notes").items(&notes, |note| *note, |note| ui::item(*note, *note)),
        ui::vstack().children((0..40).map(|line| ui::Node::from(ui::text(format!("line {line}"))))),
    )
    .into();
    let shown = shared((Arc::new(view_of(node, 50)), Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, shown, 6.0 * ROW_HEIGHT);
    let content = cx
        .debug_bounds("view-split-content")
        .expect("the pane's content");
    assert_eq!(f32::from(content.size.height), 6.0 * ROW_HEIGHT);
    assert_eq!(f32::from(content.size.width), 340.0 - 1.0);
}

#[gpui::test]
fn the_detail_of_another_item_starts_at_its_top(cx: &mut TestAppContext) {
    let shown = shared((notes_split(Some("a"), 0, false), Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, std::rc::Rc::clone(&shown), 3.0 * ROW_HEIGHT);
    let top_of = |cx: &mut gpui::VisualTestContext| {
        let pane = cx.debug_bounds("view-detail-content").expect("the detail");
        let second = cx
            .debug_bounds("view-split-second")
            .expect("the detail pane");
        f32::from(second.top() - pane.top())
    };
    let at_top = top_of(cx);
    let pane = cx
        .debug_bounds("view-split-second")
        .expect("the detail pane");
    cx.simulate_event(gpui::ScrollEvent {
        position: pane.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-60.))),
        ..Default::default()
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(top_of(cx) > at_top, "the wheel scrolled the detail");

    *shown.borrow_mut() = (notes_split(Some("b"), 0, false), Some(SurfaceStop::Item(1)));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(top_of(cx), at_top);
}

// ----- the room of the detail pane ---------------------------------------------

/// The pane's height in these tests, tall enough for a few lines of content
/// above three facts.
const DETAIL_ROOM: f32 = 400.0;

/// What the clipboard history sends for its details: a body, a divider and
/// the facts, in a stack.
fn detail_with_facts(body: ui::Node<String>, facts: &[(String, String)]) -> Arc<ValidView<String>> {
    detail_with_facts_shape(body, facts, true)
}

/// [`detail_with_facts`], with the divider before the facts if `divider`.
fn detail_with_facts_shape(
    body: ui::Node<String>,
    facts: &[(String, String)],
    divider: bool,
) -> Arc<ValidView<String>> {
    let notes = ["a"];
    let stack = ui::vstack().key("body").gap(Gap::Medium).child(body);
    let stack = if divider {
        stack.child(ui::divider())
    } else {
        stack
    };
    let detail = ui::detail(
        "a",
        stack.child(ui::facts(facts.iter().cloned()).key("facts")),
    );
    let list = ui::list("Notes").items(&notes, |note| *note, |note| ui::item(*note, *note));
    Arc::new(view_of(ui::with_detail(list, Some(detail)).into(), 50))
}

/// The detail of `body` drawn selected, with the owner's scroll cell.
fn detail_room(
    cx: &mut TestAppContext,
    body: ui::Node<String>,
) -> (&mut gpui::VisualTestContext, DetailScroll) {
    detail_room_of(cx, body, &three_facts(), LIST_WIDTH)
}

fn three_facts() -> Vec<(String, String)> {
    [("Type", "Text"), ("Copied", "just now"), ("Size", "5 B")]
        .into_iter()
        .map(|(label, value)| (label.to_owned(), value.to_owned()))
        .collect()
}

/// [`detail_room`] with the facts `facts` and a surface `width` wide.
/// The surface width of the test with a pane narrower than a fact's cell.
const NARROW: f32 = 200.0;

fn detail_room_of<'a>(
    cx: &'a mut TestAppContext,
    body: ui::Node<String>,
    facts: &[(String, String)],
    width: f32,
) -> (&'a mut gpui::VisualTestContext, DetailScroll) {
    cx.update(torchsnap_ui::theme::init);
    let view = detail_with_facts(body, facts);
    let scroll = DetailScroll::default();
    let owner = scroll.clone();
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        // The probe is 680 wide; a narrower surface sits in a parent of
        // its own width, as the launcher's card is as wide as its list.
        gpui::div()
            .w(px(width))
            .child(
                ViewSurface::new(
                    Arc::clone(&view),
                    HashMap::new(),
                    Arc::new(SystemClock),
                    DETAIL_ROOM,
                )
                .session(1)
                .list_width(width * detail::split_share(ui::Share::TwoFifths).fraction())
                .selected(Some(SurfaceStop::Item(0)))
                .detail_scroll(owner.clone()),
            )
            .into_any_element()
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    (cx, scroll)
}

fn code_of(text: &str) -> ui::Node<String> {
    ui::code(text).wrap(true).into()
}

/// Bodies a detail may have: a line, an emoji, a picture and a long text.
fn detail_bodies() -> Vec<(&'static str, ui::Node<String>)> {
    vec![
        ("one line", code_of("hello")),
        ("emoji", code_of("\u{1F600}")),
        (
            "picture",
            ui::image(ui::ImageRef::key("photo"), ui::Alt::text("A photo")).into(),
        ),
        (
            "long text",
            code_of(&(0..200).map(|n| format!("line {n}\n")).collect::<String>()),
        ),
    ]
}

#[gpui::test]
fn the_facts_of_a_detail_sit_at_the_bottom_of_the_pane(cx: &mut TestAppContext) {
    for (name, body) in detail_bodies() {
        let (cx, _) = detail_room(cx, body);
        let pane = cx.debug_bounds("view-split-second").expect("the pane");
        let facts = cx
            .debug_bounds("view-facts:/#1/body/facts")
            .expect("the facts");
        // The pane's own border (the focus ring's place) is 1 point wide.
        assert_eq!(
            f32::from(facts.bottom()),
            f32::from(pane.bottom()) - DetailPane::BORDER - detail::PANE_PADDING,
            "{name}: the facts end one padding above the pane's bottom"
        );
        assert_eq!(
            f32::from(facts.size.height),
            facts_grid_height(3, 373.0),
            "{name}: the facts take their natural height"
        );
    }
}

#[gpui::test]
fn a_detail_that_fits_its_pane_shows_no_scrollbar(cx: &mut TestAppContext) {
    for (name, body) in detail_bodies().into_iter().take(3) {
        let (cx, scroll) = detail_room(cx, body);
        let handle = scroll.borrow().handle.clone().expect("the pane's scroll");
        assert!(
            !torchsnap_ui::layout::detail_pane::overflows(&handle),
            "{name}: the pane overflows"
        );
        assert!(
            cx.debug_bounds(torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR)
                .is_none(),
            "{name}: a scrollbar is drawn"
        );
    }
}

#[gpui::test]
fn a_long_text_shows_a_scrollbar(cx: &mut TestAppContext) {
    let (_, body) = detail_bodies().pop().expect("the long text");
    let (cx, _) = detail_room(cx, body);
    assert!(
        cx.debug_bounds(torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR)
            .is_some(),
        "no scrollbar for 200 lines"
    );
}

#[gpui::test]
fn the_body_and_the_facts_stand_one_stack_gap_apart(cx: &mut TestAppContext) {
    // A long text fills the room, so nothing but the gaps stands between
    // it and the facts: the space under the body, then the divider and
    // the gap that separates it from the facts.
    let (_, long_text) = detail_bodies().pop().expect("the long text");
    let (cx, _) = detail_room(cx, long_text);
    let body = cx
        .debug_bounds("view-code:/#1/body/#0")
        .expect("the body's code");
    let facts = cx.debug_bounds("view-facts:/#1/body/facts").expect("facts");
    let gap = Gap::Medium.points();
    let divider = HOST.divider;
    assert_eq!(
        f32::from(facts.top() - body.bottom()),
        gap + divider + gap,
        "{body:?} {facts:?}"
    );
}

#[gpui::test]
fn a_picture_wider_than_the_pane_is_tall_fits_above_the_facts(cx: &mut TestAppContext) {
    let (cx, scroll) = detail_room(
        cx,
        ui::image(ui::ImageRef::key("photo"), ui::Alt::text("A photo")).into(),
    );
    let handle = scroll.borrow().handle.clone().expect("the pane's scroll");
    assert!(!torchsnap_ui::layout::detail_pane::overflows(&handle));
    let image = cx
        .debug_bounds("view-image:/#1/body/#0")
        .expect("the image");
    let facts = cx.debug_bounds("view-facts:/#1/body/facts").expect("facts");
    assert!(image.bottom() <= facts.top(), "{image:?} above {facts:?}");
}

#[gpui::test]
fn a_detail_without_facts_at_its_end_is_drawn_as_one(cx: &mut TestAppContext) {
    let notes = ["a"];
    let detail = ui::detail(
        "a",
        ui::vstack()
            .key("body")
            .child(ui::facts([("Type", "Text")]).key("facts"))
            .child(ui::text("after the facts").key("after")),
    );
    let list = ui::list("Notes").items(&notes, |note| *note, |note| ui::item(*note, *note));
    let view = Arc::new(view_of(ui::with_detail(list, Some(detail)).into(), 50));
    let shown = shared((view, Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, shown, DETAIL_ROOM);
    let pane = cx.debug_bounds("view-split-second").expect("the pane");
    let facts = cx.debug_bounds("view-facts:/#1/body/facts").expect("facts");
    assert!(
        f32::from(facts.top() - pane.top()) < 40.0,
        "the facts stayed at the top: {facts:?} in {pane:?}"
    );
}

#[gpui::test]
fn facts_alone_in_a_detail_are_drawn_as_one(cx: &mut TestAppContext) {
    let notes = ["a"];
    let detail = ui::detail(
        "a",
        ui::vstack()
            .key("body")
            .child(ui::facts([("Type", "Text")]).key("facts")),
    );
    let list = ui::list("Notes").items(&notes, |note| *note, |note| ui::item(*note, *note));
    let view = Arc::new(view_of(ui::with_detail(list, Some(detail)).into(), 50));
    let shown = shared((view, Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, shown, DETAIL_ROOM);
    let pane = cx.debug_bounds("view-split-second").expect("the pane");
    let facts = cx.debug_bounds("view-facts:/#1/body/facts").expect("facts");
    assert!(
        f32::from(facts.top() - pane.top()) < 40.0,
        "{facts:?} in {pane:?}"
    );
}

#[gpui::test]
fn a_long_text_scrolls_inside_the_body_and_the_facts_stay_in_view(cx: &mut TestAppContext) {
    let (_, body) = detail_bodies().pop().expect("the long text");
    let (cx, scroll) = detail_room(cx, body);
    let pane = cx.debug_bounds("view-split-second").expect("the pane");
    let facts = cx.debug_bounds("view-facts:/#1/body/facts").expect("facts");
    assert!(facts.bottom() <= pane.bottom(), "{facts:?} in {pane:?}");
    // The pane has nothing to scroll: the code in it does, so the owner's
    // keys reach the code.
    assert!(scroll.borrow().overflows(), "the owner sees no overflow");
    assert!(scroll.borrow().code.is_some(), "the code's list is unknown");
}

// ----- the width of the detail pane ---------------------------------------------

#[gpui::test]
fn the_width_and_the_footer_the_host_works_out_are_the_detail_panes_real_ones(
    cx: &mut TestAppContext,
) {
    // The launcher passes the width its list pane has, the share of the
    // card the split gives the list.
    let share = ui::Share::TwoFifths;
    let list_width = LIST_WIDTH * detail::split_share(share).fraction();
    let facts = [("Type", "Text"), ("Copied", "52 min ago")]
        .map(|(label, value)| (label.to_owned(), value.to_owned()));
    cx.update(torchsnap_ui::theme::init);
    let view = detail_with_facts(code_of("one\ntwo"), &facts);
    let shown = Arc::clone(&view);
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        ViewSurface::new(
            Arc::clone(&shown),
            HashMap::new(),
            Arc::new(SystemClock),
            8.0 * ROW_HEIGHT,
        )
        .session(1)
        .list_width(list_width)
        .selected(Some(SurfaceStop::Item(0)))
        .into_any_element()
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let content = cx
        .debug_bounds("view-detail-content")
        .expect("the detail's content");
    let real_inner = f32::from(content.size.width) - 2.0 * detail::PANE_PADDING;
    let worked_out = detail::detail_inner_width(list_width, share);
    assert!(
        (worked_out - real_inner).abs() <= 1.0,
        "the host works out {worked_out} points, the pane has {real_inner}"
    );

    let pane = cx.debug_bounds("view-split-second").expect("the pane");
    let hairline = cx
        .debug_bounds("view-detail-hairline")
        .expect("the hairline");
    let real_footer = f32::from(pane.bottom() - hairline.top()) - DetailPane::BORDER;
    let split = view.split().expect("a split");
    let model::ValidPane::Detail(detail) = split.second() else {
        panic!("a detail pane");
    };
    let node = detail.content().expect("the detail's content");
    let worked_out = detail::tail(node, worked_out).expect("a tail").height;
    assert!(
        (worked_out - real_footer).abs() <= 1.0,
        "the host works out a footer of {worked_out} points, it is {real_footer}"
    );
}

// ----- a wrapped code block in a detail pane -------------------------------

/// A paragraph of `words` words without a line break, which wraps in a pane.
fn paragraph(words: usize) -> String {
    (0..words)
        .map(|word| format!("word{word}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The wrapped code of a detail drawn in `DETAIL_ROOM`: its box, the facts'
/// box and the metrics of its list, which hold every row's real height
/// once all rows are in view.
fn wrapped_code_of(
    cx: &mut TestAppContext,
    text: &str,
) -> (
    gpui::Bounds<gpui::Pixels>,
    gpui::Bounds<gpui::Pixels>,
    torchsnap_ui::scroll::scrollbar::Metrics,
) {
    let (cx, scroll) = detail_room(cx, code_of(text));
    let code = cx
        .debug_bounds("view-code:/#1/body/#0")
        .expect("the body's code");
    let facts = cx.debug_bounds("view-facts:/#1/body/facts").expect("facts");
    let list = scroll.borrow().code.clone().expect("the code's list");
    let metrics = cx.update(|_, cx| list.read(cx).metrics());
    (code, facts, metrics)
}

/// The space between the end of the body's code and the facts: the stack's
/// gap, the divider and the gap after it.
fn body_to_facts() -> f32 {
    let gap = Gap::Medium.points();
    gap + HOST.divider + gap
}

#[gpui::test]
fn a_wrapped_text_fills_the_room_down_to_the_facts(cx: &mut TestAppContext) {
    // A short text, a paragraph that wraps into a few rows and a line the
    // wrapper breaks inside the word all take the whole room, which a
    // short one does not use up with its rows.
    let url = format!("https://example.org/{}", "path/".repeat(40));
    for (name, text) in [
        ("short", "one\ntwo".to_owned()),
        ("paragraph", paragraph(40)),
        ("url", url),
    ] {
        let (code, facts, metrics) = wrapped_code_of(cx, &text);
        assert_eq!(
            f32::from(facts.top() - code.bottom()),
            body_to_facts(),
            "{name}: {code:?} {facts:?}"
        );
        assert!(code.size.height > px(60.0), "{name}: {code:?}");
        assert!(!metrics.is_scrollable(), "{name}: the code scrolls");
    }
}

#[gpui::test]
fn a_wrapped_paragraph_taller_than_the_room_stops_at_the_facts_and_scrolls(
    cx: &mut TestAppContext,
) {
    let (code, facts, metrics) = wrapped_code_of(cx, &paragraph(2000));
    assert!(metrics.is_scrollable(), "{metrics:?}");
    assert_eq!(
        f32::from(facts.top() - code.bottom()),
        body_to_facts(),
        "{code:?} {facts:?}"
    );
}

/// The detail of `body` alone, without facts, drawn selected in `DETAIL_ROOM`.
fn detail_without_facts(
    cx: &mut TestAppContext,
    body: ui::Node<String>,
) -> &mut gpui::VisualTestContext {
    let notes = ["a"];
    let detail = ui::detail("a", ui::vstack().key("body").child(body));
    let list = ui::list("Notes").items(&notes, |note| *note, |note| ui::item(*note, *note));
    let view = Arc::new(view_of(ui::with_detail(list, Some(detail)).into(), 50));
    let shown = shared((view, Some(SurfaceStop::Item(0))));
    split_surface(cx, shown, DETAIL_ROOM)
}

#[gpui::test]
fn a_wrapped_text_in_a_detail_without_facts_fills_the_pane(cx: &mut TestAppContext) {
    let cx = detail_without_facts(cx, code_of("one\ntwo"));
    let pane = cx.debug_bounds("view-split-second").expect("the pane");
    let code = cx
        .debug_bounds("view-code:/#1/body/#0")
        .expect("the body's code");
    // The pane's border and padding stand around the code.
    let around = DetailPane::BORDER + detail::PANE_PADDING;
    assert!(
        (f32::from(pane.bottom() - code.bottom()) - around).abs() <= 1.0,
        "{code:?} in {pane:?}"
    );
}

#[gpui::test]
fn a_wrapped_text_under_a_picture_that_takes_the_pane_keeps_a_few_lines(cx: &mut TestAppContext) {
    let body: ui::Node<String> = ui::vstack()
        .child(ui::image(
            ui::ImageRef::key("photo"),
            ui::Alt::text("A photo"),
        ))
        .child(code_of("one\ntwo"))
        .into();
    let cx = detail_without_facts(cx, body);
    let code = cx
        .debug_bounds("view-code:/#1/body/#0/#1")
        .expect("the text under the picture");
    assert!(f32::from(code.size.height) >= 60.0, "{code:?}");
}

#[gpui::test]
fn unwrapped_code_in_a_detail_keeps_the_height_of_its_lines(cx: &mut TestAppContext) {
    let (cx, _) = detail_room(cx, ui::code(paragraph(2000)).wrap(false).into());
    let code = cx
        .debug_bounds("view-code:/#1/body/#0")
        .expect("the body's code");
    assert_eq!(f32::from(code.size.height), 20.0);
}

#[gpui::test]
fn wrapped_code_without_a_pane_width_keeps_the_height_of_its_lines(cx: &mut TestAppContext) {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::code(paragraph(2000)).wrap(true).key("code"))
        .into();
    let cx = drawn_view(cx, node, 6.0 * ROW_HEIGHT);
    let code = cx
        .debug_bounds("view-code:/code")
        .expect("the code is drawn");
    assert_eq!(f32::from(code.size.height), 20.0);
}

// ----- the loading state of the detail pane ----------------------------------------

/// Lets the clock pass by `by` and draws what the timers due ask for.
fn pass(cx: &mut gpui::VisualTestContext, by: std::time::Duration) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

const BEFORE_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(149);
const ONE_MS: std::time::Duration = std::time::Duration::from_millis(1);

#[gpui::test]
fn the_detail_pane_shows_its_loading_state_only_after_150_ms(cx: &mut TestAppContext) {
    let shown = shared((notes_split(Some("b"), 0, false), Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, shown, 6.0 * ROW_HEIGHT);
    let pane = cx
        .debug_bounds("view-detail-loading")
        .expect("the pane's place");
    assert!(cx.debug_bounds("loading-ghost").is_none(), "drawn at once");
    pass(cx, BEFORE_DEBOUNCE);
    assert!(
        cx.debug_bounds("loading-ghost").is_none(),
        "drawn before 150 ms"
    );
    pass(cx, ONE_MS);
    let ghost = cx
        .debug_bounds("loading-ghost")
        .expect("drawn after 150 ms");
    assert!(pane.contains(&ghost.center()), "{ghost:?} in {pane:?}");
}

#[gpui::test]
fn a_detail_that_arrives_in_time_never_shows_the_loading_state(cx: &mut TestAppContext) {
    let shown = shared((notes_split(Some("b"), 0, false), Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, std::rc::Rc::clone(&shown), 6.0 * ROW_HEIGHT);
    pass(cx, std::time::Duration::from_millis(100));
    *shown.borrow_mut() = (notes_split(Some("a"), 0, false), Some(SurfaceStop::Item(0)));
    pass(cx, ONE_MS);
    assert!(cx.debug_bounds("view-detail-content").is_some());
    pass(cx, std::time::Duration::from_millis(500));
    assert!(cx.debug_bounds("loading-ghost").is_none());
}

#[gpui::test]
fn moving_the_selection_restarts_the_wait_also_while_the_view_sends_no_detail(
    cx: &mut TestAppContext,
) {
    // `with_detail(list, None)` holds no key of its own, so the wait follows
    // the selection.
    let shown = shared((notes_split(None, 0, false), Some(SurfaceStop::Item(0))));
    let cx = split_surface(cx, std::rc::Rc::clone(&shown), 6.0 * ROW_HEIGHT);
    pass(cx, std::time::Duration::from_millis(100));
    shown.borrow_mut().1 = Some(SurfaceStop::Item(1));
    pass(cx, ONE_MS);
    // 101 ms after the first wait began and 1 ms after the second.
    pass(cx, std::time::Duration::from_millis(100));
    assert!(
        cx.debug_bounds("loading-ghost").is_none(),
        "the second wait inherited the first one's age"
    );
    pass(cx, std::time::Duration::from_millis(50));
    assert!(cx.debug_bounds("loading-ghost").is_some());
}

// ----- the facts area: a label over its value, in cells that wrap ------------------

fn facts_of(count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|n| (format!("Label {n}"), format!("Value {n}")))
        .collect()
}

fn fact(cx: &mut gpui::VisualTestContext, index: usize) -> gpui::Bounds<gpui::Pixels> {
    let selector: &'static str = format!("view-fact:/#1/body/facts:{index}").leak();
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("fact {index} is drawn"))
}

#[test]
fn facts_fill_columns_of_cells_that_fit_the_width() {
    assert_eq!(fact_columns(373.0), 2);
    assert_eq!(fact_columns(152.0 * 3.0 - 24.0), 3);
    assert_eq!(fact_columns(128.0), 1);
    assert_eq!(fact_columns(40.0), 1, "a pane narrower than a cell has one");
}

#[test]
fn the_height_of_the_facts_is_their_rows_of_a_label_over_a_value() {
    let cell = HOST.text_caption + FACT_CELL_GAP + HOST.text_body;
    assert_eq!(facts_grid_height(3, 373.0), 2.0 * cell + FACT_ROW_GAP);
    assert_eq!(facts_grid_height(2, 373.0), cell);
    assert_eq!(facts_grid_height(0, 373.0), 0.0);
}

#[gpui::test]
fn a_fact_stands_as_its_label_over_its_value_and_facts_wrap_into_rows(cx: &mut TestAppContext) {
    let (cx, _) = detail_room(cx, code_of("hello"));
    let (first, second, third) = (fact(cx, 0), fact(cx, 1), fact(cx, 2));
    assert_eq!(first.top(), second.top(), "two cells share a row");
    assert!(second.left() > first.right(), "the cells have a gap");
    assert_eq!(
        first.left(),
        third.left(),
        "the row wraps to the first column"
    );
    assert_eq!(
        f32::from(third.top() - first.bottom()),
        FACT_ROW_GAP,
        "{first:?} {third:?}"
    );
    assert_eq!(f32::from(first.size.width), FACT_CELL_WIDTH);
    assert_eq!(
        f32::from(first.size.height),
        HOST.text_caption + FACT_CELL_GAP + HOST.text_body
    );
}

#[gpui::test]
fn many_facts_take_more_rows_and_the_body_gives_them_the_room(cx: &mut TestAppContext) {
    let (cx, scroll) = detail_room_of(cx, code_of("hello"), &facts_of(9), LIST_WIDTH);
    let pane = cx.debug_bounds("view-split-second").expect("the pane");
    let last = fact(cx, 8);
    assert_eq!(
        f32::from(last.bottom()),
        f32::from(pane.bottom()) - DetailPane::BORDER - detail::PANE_PADDING,
        "the last row ends at the pane's padding"
    );
    let handle = scroll.borrow().handle.clone().expect("the pane's scroll");
    assert!(!torchsnap_ui::layout::detail_pane::overflows(&handle));
}

#[gpui::test]
fn a_pane_narrower_than_a_cell_stacks_the_facts_in_one_column(cx: &mut TestAppContext) {
    let (cx, _) = detail_room_of(cx, code_of("hello"), &three_facts(), NARROW);
    let pane = cx.debug_bounds("view-split-second").expect("the pane");
    let (first, second) = (fact(cx, 0), fact(cx, 1));
    assert_eq!(first.left(), second.left());
    assert!(second.top() > first.bottom());
    assert!(
        first.right() <= pane.right() - px(detail::PANE_PADDING),
        "{first:?} in {pane:?}"
    );
}

// ----- the hairline above the facts of a pane --------------------------------------

#[gpui::test]
fn the_footer_draws_one_hairline_above_the_facts_with_a_divider_or_without(
    cx: &mut TestAppContext,
) {
    for divider in [true, false] {
        let view = detail_with_facts_shape(code_of("hello"), &three_facts(), divider);
        let shown = shared((view, Some(SurfaceStop::Item(0))));
        let cx = split_surface(cx, shown, DETAIL_ROOM);
        // The gadget's own divider is absorbed by the footer's hairline.
        assert!(
            cx.debug_bounds("view-divider:/#1/body/#1").is_none(),
            "divider {divider}: the gadget's divider is drawn as well"
        );
        let facts = cx.debug_bounds("view-facts:/#1/body/facts").expect("facts");
        let line = cx
            .debug_bounds("view-detail-hairline")
            .expect("the footer's hairline");
        assert_eq!(
            f32::from(facts.top() - line.bottom()),
            Gap::Medium.points(),
            "divider {divider}: the stack's gap lies between hairline and facts"
        );
    }
}

// ----- a picture whole in its box -------------------------------------------------

/// A PNG of `width` by `height` pixels.
fn png_of(width: u32, height: u32) -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(width, height, |x, y| {
        image::Rgba([(x * 255 / width) as u8, (y * 255 / height) as u8, 90, 255])
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(picture)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");
    bytes
}

/// A one-image view drawn at the probe's width (the box is 648 points wide)
/// with the picture the host's decode makes of a `width` by `height` source
/// for the box the frame asked for. Returns the bounds of the image's box
/// and of the picture element.
fn picture_in_box(
    cx: &mut TestAppContext,
    (width, height): (u32, u32),
    fit: ui::ImageFit,
) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    cx.update(torchsnap_ui::theme::init);
    let node: ui::Node<String> = ui::vstack()
        .child(
            ui::image(
                ui::ImageRef::bytes("photo", vec![1u8, 2, 3]),
                ui::Alt::text("A photo"),
            )
            .fit(fit)
            .key("photo"),
        )
        .into();
    let view = Arc::new(view_of(node, 50));
    let shown: std::rc::Rc<std::cell::RefCell<HashMap<ImageRequest, ShownImage>>> =
        std::rc::Rc::default();
    let asked: std::rc::Rc<std::cell::RefCell<Vec<Vec<ImageRequest>>>> = std::rc::Rc::default();
    let (draw_shown, draw_asked) = (std::rc::Rc::clone(&shown), std::rc::Rc::clone(&asked));
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        let asked = std::rc::Rc::clone(&draw_asked);
        ViewSurface::new(
            Arc::clone(&view),
            HashMap::new(),
            Arc::new(SystemClock),
            600.0,
        )
        .session(1)
        .images(Arc::new(draw_shown.borrow().clone()))
        .on_images(move |requests, _, _| asked.borrow_mut().push(requests))
        .into_any_element()
    });
    next_frame(cx);
    let wanted = asked
        .borrow()
        .last()
        .and_then(|requests| requests.first().cloned())
        .expect("the frame asks for its picture");
    let picture = torchsnap_ui::image::decode_box(
        gpui::ImageFormat::Png,
        &png_of(width, height),
        wanted.box_px,
        wanted.fit,
    )
    .expect("the picture decodes");
    shown
        .borrow_mut()
        .insert(wanted, ShownImage::Ready(Arc::new(picture)));
    cx.update(|window, _| window.refresh());
    next_frame(cx);
    (
        cx.debug_bounds("view-image:/photo").expect("the box"),
        cx.debug_bounds("view-image-picture:/photo")
            .expect("the picture"),
    )
}

/// The element of a picture is the image's box, whatever the picture's shape.
/// The box is where `object_fit` finds the room to put the whole picture in
/// the middle; that the picture is then whole and centred is the pixel test
/// of the visual module.
#[gpui::test]
fn the_picture_element_is_the_image_box_for_every_shape_of_picture(cx: &mut TestAppContext) {
    // (what, source size, fit, red today)
    let cases = [
        ("portrait 3:4", (300, 400), ui::ImageFit::Contain),
        ("landscape 16:9", (1600, 900), ui::ImageFit::Contain),
        ("landscape 2:1", (800, 400), ui::ImageFit::Contain),
        ("square", (400, 400), ui::ImageFit::Contain),
        (
            "4:3 (a guard, fits already)",
            (400, 300),
            ui::ImageFit::Contain,
        ),
        (
            "cover, a small portrait the decode does not crop",
            (60, 90),
            ui::ImageFit::Cover,
        ),
        (
            "cover, a large portrait (a guard, the decode crops to the box)",
            (600, 900),
            ui::ImageFit::Cover,
        ),
    ];
    let mut wrong = Vec::new();
    for (what, size, fit) in cases {
        let (frame, picture) = picture_in_box(cx, size, fit);
        if frame != picture {
            wrong.push(format!(
                "{what}: the box is {} x {} and the picture element {} x {}",
                f32::from(frame.size.width),
                f32::from(frame.size.height),
                f32::from(picture.size.width),
                f32::from(picture.size.height),
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ----- an image beside other nodes in a row ---------------------------------------

/// A text long enough to wrap in a row of any width these tests use.
fn long_text() -> String {
    "A caption that is long enough to run over several lines in a narrow share of a row. ".repeat(4)
}

fn image_node(key: &str, alt: Option<&str>) -> ui::Node<String> {
    ui::image(
        ui::ImageRef::key("photo"),
        alt.map_or_else(ui::Alt::decorative, ui::Alt::text),
    )
    .key(key)
    .into()
}

/// `row` as the only node of a view that stands in a parent `width` points
/// wide, drawn after its first frames. Its content is `width - 32` wide.
fn row_in(
    cx: &mut TestAppContext,
    row: ui::Node<String>,
    width: f32,
) -> &mut gpui::VisualTestContext {
    cx.update(torchsnap_ui::theme::init);
    let node: ui::Node<String> = ui::vstack().key("root").child(row).into();
    let view = Arc::new(view_of(node, 50));
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        gpui::div()
            .w(px(width))
            .child(
                ViewSurface::new(
                    Arc::clone(&view),
                    HashMap::new(),
                    Arc::new(SystemClock),
                    600.0,
                )
                .session(1),
            )
            .into_any_element()
    });
    next_frame(cx);
    cx.update(|window, _| window.refresh());
    next_frame(cx);
    cx
}

fn bounds_of(cx: &mut gpui::VisualTestContext, selector: &str) -> gpui::Bounds<gpui::Pixels> {
    let selector: &'static str = selector.to_owned().leak();
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn row_gap() -> f32 {
    Gap::Medium.points()
}

#[gpui::test]
fn an_image_in_a_row_takes_a_third_of_it_at_most_240_points_and_the_text_wraps_in_the_rest(
    cx: &mut TestAppContext,
) {
    for (width, third) in [(480.0, 448.0 / 3.0), (720.0, 688.0 / 3.0), (1200.0, 240.0)] {
        let row = ui::hstack()
            .key("row")
            .gap(Gap::Medium)
            .child(image_node("img", Some("A photo")))
            .child(ui::text(long_text()).key("txt"));
        let cx = row_in(cx, row.into(), width);
        let image = bounds_of(cx, "view-image:/root/row/img");
        let text = bounds_of(cx, "view-text:/root/row/txt");
        let row_width = width - 32.0;
        let wrong = format!("width {width}: image {image:?} text {text:?}");
        assert!((f32::from(image.size.width) - third).abs() < 0.6, "{wrong}");
        assert!(
            (f32::from(image.size.height) - f32::from(image.size.width) * 0.75).abs() < 0.6,
            "{wrong}"
        );
        assert_eq!(text.left(), image.right() + px(row_gap()), "{wrong}");
        let rest = row_width - f32::from(image.size.width) - row_gap();
        assert!((f32::from(text.size.width) - rest).abs() < 1.0, "{wrong}");
        assert!(
            f32::from(text.size.height) >= 3.0 * HOST.text_body,
            "the text does not wrap in its share: {wrong}"
        );
    }
}

#[gpui::test]
fn an_image_in_a_row_keeps_the_top_and_its_shape_whatever_the_stack_aligns(
    cx: &mut TestAppContext,
) {
    let mut tops = Vec::new();
    for align in [
        ui::Align::Start,
        ui::Align::Center,
        ui::Align::End,
        ui::Align::Stretch,
    ] {
        let row = ui::hstack()
            .key("row")
            .gap(Gap::Medium)
            .align(align)
            .child(image_node("img", Some("A photo")))
            .child(ui::text(long_text()).key("txt"));
        let cx = row_in(cx, row.into(), 720.0);
        let image = bounds_of(cx, "view-image:/root/row/img");
        assert!(
            (f32::from(image.size.height) - f32::from(image.size.width) * 0.75).abs() < 0.6,
            "{align:?}: the box is {image:?}"
        );
        tops.push((align, image.top()));
    }
    for (align, top) in &tops {
        assert_eq!(*top, tops[0].1, "{align:?} moved the image");
    }
}

#[gpui::test]
fn a_decorative_image_in_a_row_takes_a_third_too(cx: &mut TestAppContext) {
    let row = ui::hstack()
        .key("row")
        .gap(Gap::Medium)
        .child(image_node("img", None))
        .child(ui::text(long_text()).key("txt"));
    let cx = row_in(cx, row.into(), 720.0);
    let image = bounds_of(cx, "view-image:/root/row/img");
    assert!(
        (f32::from(image.size.width) - 688.0 / 3.0).abs() < 0.6,
        "{image:?}"
    );
}

#[gpui::test]
fn three_images_in_a_row_stay_inside_it_and_two_leave_a_text_its_share(cx: &mut TestAppContext) {
    let three = ui::hstack()
        .key("row")
        .gap(Gap::Medium)
        .child(image_node("a", Some("A")))
        .child(image_node("b", Some("B")))
        .child(image_node("c", Some("C")));
    let cx = row_in(cx, three.into(), 480.0);
    let (first, last) = (
        bounds_of(cx, "view-image:/root/row/a"),
        bounds_of(cx, "view-image:/root/row/c"),
    );
    assert!(
        last.right() <= px(16.0 + 448.0) + px(0.5),
        "{first:?} {last:?}"
    );

    let two = ui::hstack()
        .key("row")
        .gap(Gap::Medium)
        .child(image_node("a", Some("A")))
        .child(image_node("b", Some("B")))
        .child(ui::text(long_text()).key("txt"));
    let cx = row_in(cx, two.into(), 720.0);
    let (b, text) = (
        bounds_of(cx, "view-image:/root/row/b"),
        bounds_of(cx, "view-text:/root/row/txt"),
    );
    assert!(f32::from(text.size.width) > 100.0, "{b:?} {text:?}");
    assert!(text.right() <= px(16.0 + 688.0) + px(0.5), "{b:?} {text:?}");
}

#[gpui::test]
fn the_row_item_on_an_images_path_takes_the_third_at_any_depth(cx: &mut TestAppContext) {
    // hstack[vstack[image, caption], text]
    let card = ui::hstack()
        .key("row")
        .gap(Gap::Medium)
        .child(
            ui::vstack()
                .key("card")
                .gap(Gap::Small)
                .child(image_node("img", Some("A photo")))
                .child(ui::text("A caption").key("cap")),
        )
        .child(ui::text(long_text()).key("txt"));
    let cx = row_in(cx, card.into(), 720.0);
    let image = bounds_of(cx, "view-image:/root/row/card/img");
    let caption = bounds_of(cx, "view-text:/root/row/card/cap");
    let text = bounds_of(cx, "view-text:/root/row/txt");
    assert!(
        (f32::from(image.size.width) - 688.0 / 3.0).abs() < 0.6,
        "{image:?}"
    );
    assert!(
        caption.top() >= image.bottom(),
        "the caption stands under the image"
    );
    assert_eq!(caption.left(), image.left());
    assert!(
        text.left() >= image.right() + px(row_gap()) - px(0.5),
        "{image:?} {text:?}"
    );
    assert!(
        f32::from(text.size.height) >= 3.0 * HOST.text_body,
        "{text:?}"
    );

    // hstack[vstack[vstack[image, caption]], text]
    let deeper = ui::hstack()
        .key("row")
        .gap(Gap::Medium)
        .child(
            ui::vstack().key("outer").child(
                ui::vstack()
                    .key("card")
                    .child(image_node("img", Some("A photo")))
                    .child(ui::text("A caption").key("cap")),
            ),
        )
        .child(ui::text(long_text()).key("txt"));
    let cx = row_in(cx, deeper.into(), 720.0);
    let image = bounds_of(cx, "view-image:/root/row/outer/card/img");
    let text = bounds_of(cx, "view-text:/root/row/txt");
    assert!(
        (f32::from(image.size.width) - 688.0 / 3.0).abs() < 0.6,
        "{image:?}"
    );
    assert!(
        f32::from(text.size.height) >= 3.0 * HOST.text_body,
        "{text:?}"
    );

    // hstack[hstack[image, text], text]: the inner row is the item, and its
    // image is a third of it.
    let inner = ui::hstack()
        .key("row")
        .gap(Gap::Medium)
        .child(
            ui::hstack()
                .key("inner")
                .gap(Gap::Medium)
                .child(image_node("img", Some("A photo")))
                .child(ui::text("Beside").key("beside")),
        )
        .child(ui::text(long_text()).key("txt"));
    let cx = row_in(cx, inner.into(), 720.0);
    let image = bounds_of(cx, "view-image:/root/row/inner/img");
    assert!(
        (f32::from(image.size.width) - 688.0 / 3.0 / 3.0).abs() < 1.5,
        "{image:?}"
    );
}

#[gpui::test]
fn an_image_in_a_column_with_no_row_above_keeps_the_width_of_its_column(cx: &mut TestAppContext) {
    let column = ui::vstack()
        .key("col")
        .child(image_node("img", Some("A photo")))
        .child(ui::text("A caption").key("cap"));
    let cx = row_in(cx, column.into(), 720.0);
    let image = bounds_of(cx, "view-image:/root/col/img");
    assert_eq!(f32::from(image.size.width), 688.0);
}

#[gpui::test]
fn an_image_in_a_row_of_an_inline_frame_takes_a_third_of_it_too(cx: &mut TestAppContext) {
    cx.update(torchsnap_ui::theme::init);
    let row: model::Content = ui::hstack()
        .gap(Gap::Medium)
        .child(ui::image(ui::ImageRef::asset("pic.png"), ui::Alt::text("A photo")).key("img"))
        .child(ui::text(long_text()).key("txt"))
        .into();
    let content = Arc::new(content_of(row));
    let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
        gpui::div()
            .w(px(480.0))
            .child(InlineFrame::new(
                torchsnap_ui::a11y::Accessible::labelled(
                    torchsnap_ui::a11y::Role::ListBoxOption,
                    "Photo",
                ),
                Arc::clone(&content),
                HashMap::new(),
                Arc::new(SystemClock),
            ))
            .into_any_element()
    });
    next_frame(cx);
    next_frame(cx);
    let image = bounds_of(cx, "view-image:/img");
    let text = bounds_of(cx, "view-text:/txt");
    let wrong = format!("image {image:?} text {text:?}");
    // The text takes what the image and the gap leave, so the three parts
    // add up to the row.
    let row_width = f32::from(image.size.width) + row_gap() + f32::from(text.size.width);
    assert!(
        row_width < 480.0,
        "the frame is as wide as its parent: {wrong}"
    );
    assert!(
        (f32::from(image.size.width) - row_width / 3.0).abs() < 0.6,
        "the image is not a third of the row: {wrong}"
    );
    assert!(
        (f32::from(image.size.height) - f32::from(image.size.width) * 0.75).abs() < 0.6,
        "{wrong}"
    );
    assert_eq!(text.left(), image.right() + px(row_gap()), "{wrong}");
    assert!(
        f32::from(text.size.height) >= 3.0 * HOST.text_body,
        "the text does not wrap in its share: {wrong}"
    );
}

#[gpui::test]
fn a_box_narrower_than_its_column_follows_the_align_of_its_stack(cx: &mut TestAppContext) {
    // The probe is 1200 wide and the view room 600 high, so the box is
    // 800 wide in a column of 1168 that starts 16 points in.
    let (column_left, column_width, box_width) = (16.0, 1168.0, 800.0);
    for (align, left) in [
        (ui::Align::Start, column_left),
        (
            ui::Align::Center,
            column_left + (column_width - box_width) / 2.0,
        ),
        (ui::Align::End, column_left + column_width - box_width),
        (ui::Align::Stretch, column_left),
    ] {
        let column = ui::vstack()
            .key("col")
            .align(align)
            .child(image_node("img", Some("A photo")))
            .child(ui::text("A caption").key("cap"));
        let cx = row_in(cx, column.into(), 1200.0);
        let image = bounds_of(cx, "view-image:/root/col/img");
        assert!(
            (f32::from(image.size.width) - box_width).abs() < 0.6,
            "{align:?}: the box is {image:?}"
        );
        assert!(
            (f32::from(image.left()) - left).abs() < 0.6,
            "{align:?}: the box starts at {} and not at {left}",
            f32::from(image.left())
        );
    }
}

#[gpui::test]
fn a_box_the_inline_room_caps_follows_the_align_of_its_stack(cx: &mut TestAppContext) {
    // The room of an inline frame is 140 points, so its box is 186.67 wide
    // in a column of 448 (480 less the frame's padding of 16 each side).
    let (column_width, box_width) = (448.0, 140.0 * 4.0 / 3.0);
    for (align, offset) in [
        (ui::Align::Start, 0.0),
        (ui::Align::Center, (column_width - box_width) / 2.0),
        (ui::Align::End, column_width - box_width),
    ] {
        cx.update(torchsnap_ui::theme::init);
        let column: model::Content = ui::vstack()
            .align(align)
            .child(ui::image(ui::ImageRef::asset("pic.png"), ui::Alt::text("A photo")).key("img"))
            .into();
        let content = Arc::new(content_of(column));
        let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
            gpui::div()
                .w(px(480.0))
                .child(InlineFrame::new(
                    torchsnap_ui::a11y::Accessible::labelled(
                        torchsnap_ui::a11y::Role::ListBoxOption,
                        "Photo",
                    ),
                    Arc::clone(&content),
                    HashMap::new(),
                    Arc::new(SystemClock),
                ))
                .into_any_element()
        });
        next_frame(cx);
        next_frame(cx);
        let frame = bounds_of(cx, "inline-view");
        let image = bounds_of(cx, "view-image:/img");
        assert!(
            (f32::from(image.size.width) - box_width).abs() < 0.6,
            "{align:?}: the box is {image:?}"
        );
        let left = f32::from(image.left() - frame.left());
        assert!(
            (left - (16.0 + offset)).abs() < 0.6,
            "{align:?}: the box starts {left} in and not {}",
            16.0 + offset
        );
    }
}
