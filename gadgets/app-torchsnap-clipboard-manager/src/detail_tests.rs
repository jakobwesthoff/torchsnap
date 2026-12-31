// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_sdk::clipboard::{ClipFormat, ClipItem};
use torchsnap_gadget_sdk::images::ImageFormat;
use torchsnap_gadget_sdk::limits::MAX_STORED_IMAGE_BYTES;
use torchsnap_gadget_sdk::logging::Level;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{self, SqlError, SqlHandle, SqlValue};
use torchsnap_gadget_sdk::testing::{self, Fakes, TestGadget, TestSession};
use torchsnap_gadget_ui::ui::primitives::{Alt, DivProps, ImageSource};
use torchsnap_gadget_ui::ui::tokens::{Color, Family, ImageFit};
use torchsnap_gadget_ui::ui::{Edges, Primitive, Size, Space};

use crate::ClipboardGadget;
use crate::history;
use crate::test_support::{content, copy, copy_text, drop_blob};
use crate::view::{HistoryMsg, HistoryView};

const COPIED: i64 = 1_793_527_200;

type Tree = Primitive<String>;

fn started() -> (TestGadget<ClipboardGadget>, SqlHandle) {
    let gadget = testing::start::<ClipboardGadget>().expect("the gadget starts");
    (gadget, sql_storage::connection())
}

/// The history view with the selection resting on the entry `id`.
fn selected(gadget: &TestGadget<ClipboardGadget>, id: &str) -> TestSession<HistoryView> {
    let mut session =
        testing::open::<HistoryView>(gadget, OpenRequest::new("")).expect("the view opens");
    drop(session.select(Some(id)));
    session
}

/// The start of a PNG, which holds its size. The gadget decodes no pixels.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(width.to_be_bytes());
    png.extend(height.to_be_bytes());
    png
}

fn copy_image(db: &SqlHandle, width: u32, height: u32) -> String {
    copy(
        db,
        COPIED,
        &[content(
            ClipFormat::Image(ImageFormat::Png),
            &png(width, height),
        )],
    )
}

fn files(paths: &[&str]) -> ClipItem {
    ClipItem::files(paths)
}

/// Says that the stored content of `format` is `bytes` long, so that no test
/// has to store so much.
fn claim_size(db: &SqlHandle, format: &str, bytes: u64) {
    db.execute(
        "UPDATE clipboard_content SET size_bytes = ?1 WHERE format = ?2",
        &[
            SqlValue::from(i64::try_from(bytes).expect("fits")),
            SqlValue::from(format),
        ],
    )
    .expect("update the size");
}

/// The parts of the detail the view sends: its root, its scroll area, the
/// padded content inside it, and the footer under it. `None` while the pane
/// shows the placeholder.
struct DetailParts<'t> {
    root: &'t DivProps<Tree>,
    area: &'t DivProps<Tree>,
    content: &'t DivProps<Tree>,
    footer: &'t DivProps<Tree>,
}

fn detail_parts(view: &Tree) -> Option<DetailParts<'_>> {
    let Primitive::Div(whole_area) = view else {
        panic!("the whole view area, got {view:?}");
    };
    let [Primitive::Div(row)] = &whole_area.children[..] else {
        panic!("a list with detail, got {:?}", whole_area.children);
    };
    let Primitive::Div(pane) = &row.children[1] else {
        panic!("the second pane is the detail");
    };
    // The placeholder, an animation, stands where the detail would.
    let Primitive::Div(shown) = &pane.children[0] else {
        return None;
    };
    let [Primitive::Div(area), Primitive::Div(footer)] = &shown.children[..] else {
        panic!("a scroll area above a footer, got {:?}", shown.children);
    };
    let [Primitive::Div(content)] = &area.children[..] else {
        panic!("the padded content, got {:?}", area.children);
    };
    Some(DetailParts {
        root: shown,
        area,
        content,
        footer,
    })
}

/// The key of the detail and one line per thing it shows, in tree order:
/// its content, then the divider and its facts. `None` for the placeholder.
fn detail(session: &TestSession<HistoryView>) -> Option<(String, Vec<String>)> {
    let DetailParts {
        area,
        content,
        footer,
        ..
    } = detail_parts(session.tree())?;
    assert!(area.scrolled_by_search_field);
    let mut lines = Vec::new();
    for child in &content.children {
        describe(child, &mut lines);
    }
    let [Primitive::Div(_divider), facts] = &footer.children[..] else {
        panic!("a divider above the facts, got {:?}", footer.children);
    };
    lines.push("divider".into());
    describe(facts, &mut lines);
    Some((area.key.clone().expect("a key"), lines))
}

fn lines(session: &TestSession<HistoryView>) -> Vec<String> {
    detail(session).expect("a detail").1
}

/// The box around the detail's image.
fn image_box(session: &TestSession<HistoryView>) -> &DivProps<Tree> {
    let content = detail_parts(session.tree()).expect("a detail").content;
    let Some(Primitive::Div(frame)) = content.children.first() else {
        panic!("the image box is the first of the content");
    };
    frame
}

/// `node` without the divs that wrap it alone.
fn unwrapped(node: &Tree) -> &Tree {
    match node {
        Primitive::Div(div) if div.children.len() == 1 => unwrapped(&div.children[0]),
        other => other,
    }
}

/// A fact as `facts` lays it out: its label in secondary text beside or
/// over its value.
fn fact_of(label: &Tree, value: &Tree) -> Option<(String, String)> {
    let Primitive::Text(label) = unwrapped(label) else {
        return None;
    };
    if label.color != Color::TextSecondary {
        return None;
    }
    let value = match unwrapped(value) {
        Primitive::Text(text) => text.text.as_str().to_owned(),
        Primitive::Time(_) => "<time>".to_owned(),
        _ => return None,
    };
    Some((label.text.as_str().to_owned(), value))
}

/// The facts of `node`: one fact as a label and its value, or rows as a
/// column of labels beside a column of values.
fn facts_of(node: &Tree) -> Option<Vec<(String, String)>> {
    let Primitive::Div(div) = node else {
        return None;
    };
    let [first, second] = &div.children[..] else {
        return None;
    };
    if let Some(fact) = fact_of(first, second) {
        return Some(vec![fact]);
    }
    let (Primitive::Div(labels), Primitive::Div(values)) = (first, second) else {
        return None;
    };
    if labels.children.len() != values.children.len() {
        return None;
    }
    labels
        .children
        .iter()
        .zip(&values.children)
        .map(|(label, value)| fact_of(label, value))
        .collect()
}

/// One line per leaf of a detail, in tree order.
fn describe(node: &Tree, lines: &mut Vec<String>) {
    if let Some(facts) = facts_of(node) {
        for (label, value) in facts {
            lines.push(format!("fact {label}: {value}"));
        }
        return;
    }
    match node {
        Primitive::Div(div) => {
            for child in &div.children {
                describe(child, lines);
            }
        }
        Primitive::Text(text) if text.family == Family::Mono => {
            lines.push(format!("code wrap={} {}", text.wrap, text.text.as_str()));
        }
        Primitive::Text(text) => lines.push(format!("text {}", text.text.as_str())),
        Primitive::Icon(icon) => lines.push(format!("icon {:?}", icon.icon)),
        Primitive::Image(image) => {
            let ImageSource::Blob(key) = &image.source else {
                panic!("a stored picture, got {:?}", image.source);
            };
            let alt = match &image.alt {
                Alt::Text(alt) => alt.as_str().to_owned(),
                Alt::Decorative => String::new(),
            };
            lines.push(format!("image {key} {alt:?}"));
        }
        other => lines.push(format!("{other:?}")),
    }
}

/// The time the facts of the shown detail say the entry was copied.
fn copied_time(session: &TestSession<HistoryView>) -> i64 {
    let footer = detail_parts(session.tree()).expect("a detail").footer;
    let mut time = None;
    for child in &footer.children {
        child.walk(&mut |node| {
            if let Primitive::Time(shown) = node {
                time = Some(shown.unix_seconds);
            }
        });
    }
    time.expect("a time among the facts")
}

fn file_icon() -> String {
    format!("icon {:?}", Icon::Hero("document-duplicate".into()))
}

// =========================================================
// Text
// =========================================================

#[test]
fn a_text_entry_shows_its_whole_text_wrapped_and_its_facts() {
    let (gadget, db) = started();
    let long = "a line that is longer than the forty characters of the list\nand a second";
    let id = copy_text(&db, COPIED, long);
    let mut session =
        testing::open::<HistoryView>(&gadget, OpenRequest::new("")).expect("the view opens");
    assert_eq!(
        detail(&session),
        None,
        "the placeholder until the selection rests"
    );

    drop(session.select(Some(&id)));

    let (key, lines) = detail(&session).expect("a detail");
    assert_eq!(key, id);
    assert_eq!(
        lines,
        [
            format!("code wrap=true {long}"),
            "divider".into(),
            "fact Type: Text".into(),
            "fact Copied: <time>".into(),
        ]
    );
}

#[test]
fn the_detail_fills_the_panes_height_and_leaves_the_overflow_to_its_scroll_area() {
    let (gadget, db) = started();
    let id = copy_text(&db, COPIED, "apple");
    let session = selected(&gadget, &id);

    let root = detail_parts(session.tree()).expect("a detail").root;

    assert_eq!(
        root.sizing.grow, 1.0,
        "the facts stand at the pane's bottom"
    );
    assert_eq!(
        root.sizing.min.height,
        Size::Points(0.0),
        "the pane holds the detail to its height, so the scroll area scrolls"
    );
}

#[test]
fn the_facts_stand_under_the_scroll_area_out_of_its_scrolling() {
    let (gadget, db) = started();
    let id = copy_text(&db, COPIED, "apple");
    let session = selected(&gadget, &id);

    let parts = detail_parts(session.tree()).expect("a detail");

    assert_eq!(
        parts.area.key.as_deref(),
        Some(id.as_str()),
        "a new entry starts at the top"
    );
    assert!(parts.area.scrolled_by_search_field);
    assert_eq!(
        parts.area.sizing.grow, 1.0,
        "the content takes the free height"
    );
    assert!(
        !parts.footer.overflow.scrolls(),
        "the footer does not scroll"
    );
    assert_eq!(parts.footer.sizing.grow, 0.0, "the footer keeps its height");
    let points = |left, right, top, bottom| Edges {
        top: Space::Points(top),
        right: Space::Points(right),
        bottom: Space::Points(bottom),
        left: Space::Points(left),
    };
    assert_eq!(parts.content.layout.padding, points(16.0, 16.0, 16.0, 0.0));
    assert_eq!(parts.content.layout.gap, Space::Points(12.0));
    assert_eq!(parts.footer.layout.padding, points(16.0, 16.0, 12.0, 16.0));
    assert_eq!(parts.footer.layout.gap, Space::Points(12.0));
}

#[test]
fn no_selection_and_a_gone_entry_show_no_detail() {
    let (gadget, db) = started();
    let id = copy_text(&db, COPIED, "apple");
    let mut session = selected(&gadget, &id);
    assert!(detail(&session).is_some());

    drop(session.select(None));
    assert_eq!(detail(&session), None);
    drop(session.select(Some("nope")));
    assert_eq!(detail(&session), None);
}

/// The host does not report the selection again, as the same entry stays
/// selected.
#[test]
fn the_shown_entry_copied_again_shows_its_new_time_and_keeps_its_picture() {
    let (gadget, db) = started();
    let id = copy_image(&db, 20, 10);
    let mut session = selected(&gadget, &id);
    let before = lines(&session);
    assert_eq!(copied_time(&session), COPIED);

    copy(
        &db,
        COPIED + 60,
        &[content(ClipFormat::Image(ImageFormat::Png), &png(20, 10))],
    );
    let cmd = session.notify(&HistoryMsg::Changed);

    assert!(cmd.effects().is_empty(), "{:?}", cmd.effects());
    assert_eq!(copied_time(&session), COPIED + 60);
    // The picture is named by the same key, so the host keeps the one it shows.
    assert_eq!(lines(&session), before);
}

/// Removing an entry changes the history before the host has moved the
/// selection, and the pane would show its placeholder in between.
#[test]
fn a_shown_entry_that_is_gone_stays_until_the_next_selection() {
    let (gadget, db) = started();
    let gone = copy_text(&db, COPIED, "apple");
    // Another entry, so the list and its pane stay.
    let next = copy_text(&db, COPIED + 1, "banana");
    let mut session = selected(&gadget, &gone);
    let shown = detail(&session);

    history::remove(&db, &gone).expect("the entry goes");
    let cmd = session.notify(&HistoryMsg::Changed);

    assert!(cmd.effects().is_empty(), "{:?}", cmd.effects());
    assert_eq!(detail(&session), shown);
    drop(session.select(Some(&next)));
    assert_eq!(detail(&session).expect("a detail").0, next);
    drop(session.select(None));
    assert_eq!(detail(&session), None);
}

#[test]
fn a_shown_entry_that_cannot_be_loaded_again_says_so_and_stays() {
    let (gadget, db) = started();
    let id = copy_text(&db, COPIED, "apple");
    let mut session = selected(&gadget, &id);
    let shown = detail(&session);

    // The first statement searches the history, the second looks the entry up.
    Fakes::current().fail_sql_after(1, SqlError::Other("injected".to_owned()));
    let cmd = session.notify(&HistoryMsg::Changed);

    let [effect] = &cmd.effects()[..] else {
        panic!("one message, got {:?}", cmd.effects());
    };
    let effect = format!("{effect:?}");
    assert!(effect.contains("Loading the entry failed: "), "{effect}");
    assert!(effect.contains("injected"), "{effect}");
    assert_eq!(detail(&session), shown);
}

#[test]
fn a_long_text_is_cut_to_the_block_text_the_host_takes() {
    let (gadget, db) = started();
    let id = copy_text(&db, COPIED, &"x".repeat(130_000));

    let shown = lines(&selected(&gadget, &id));

    assert_eq!(shown[0].len(), "code wrap=true ".len() + 128_000);
}

// =========================================================
// Markup
// =========================================================

#[test]
fn a_markup_only_entry_shows_its_markup_as_code() {
    let (gadget, db) = started();
    let html = copy(&db, COPIED, &[content(ClipFormat::Html, b"<b>bold</b>")]);
    let rtf = copy(
        &db,
        COPIED + 1,
        &[content(ClipFormat::Rtf, b"{\\rtf1 plain}")],
    );

    let shown = lines(&selected(&gadget, &html));
    assert_eq!(shown[0], "code wrap=true <b>bold</b>");
    assert_eq!(shown[2], "fact Type: HTML");
    let shown = lines(&selected(&gadget, &rtf));
    assert_eq!(shown[0], "code wrap=true {\\rtf1 plain}");
    assert_eq!(shown[2], "fact Type: Rich Text");
}

#[test]
fn markup_with_a_text_shows_the_text() {
    let (gadget, db) = started();
    let id = copy(
        &db,
        COPIED,
        &[
            content(ClipFormat::Html, b"<b>bold</b>"),
            content(ClipFormat::Text, b"bold"),
        ],
    );

    let shown = lines(&selected(&gadget, &id));

    assert_eq!(shown[0], "code wrap=true bold");
    assert_eq!(shown[2], "fact Type: HTML");
}

#[test]
fn long_markup_is_cut_to_the_block_text_the_host_takes() {
    let (gadget, db) = started();
    let id = copy(
        &db,
        COPIED,
        &[content(ClipFormat::Html, "x".repeat(130_000).as_bytes())],
    );

    let shown = lines(&selected(&gadget, &id));

    assert_eq!(shown[0].len(), "code wrap=true ".len() + 128_000);
}

// =========================================================
// Files
// =========================================================

#[test]
fn a_files_entry_lists_its_files_by_name_and_folder() {
    let (gadget, db) = started();
    let one = copy(&db, COPIED, &[files(&["/tmp/x/a.txt"])]);
    let two = copy(&db, COPIED + 1, &[files(&["/tmp/x/a.txt", "/tmp/y/b.txt"])]);

    assert_eq!(
        lines(&selected(&gadget, &one)),
        [
            file_icon(),
            "text 1 file".into(),
            "fact a.txt: /tmp/x".into(),
            "divider".into(),
            "fact Type: Files".into(),
            "fact Copied: <time>".into(),
        ]
    );
    assert_eq!(
        lines(&selected(&gadget, &two))[1..4],
        [
            "text 2 files".to_owned(),
            "fact a.txt: /tmp/x".into(),
            "fact b.txt: /tmp/y".into(),
        ]
    );
}

#[test]
fn a_files_entry_lists_at_most_64_files_and_counts_the_rest() {
    let (gadget, db) = started();
    for (files_copied, rest) in [(70, "text and 6 more files"), (65, "text and 1 more file")] {
        let paths: Vec<String> = (0..files_copied)
            .map(|n| format!("/tmp/f{n}.txt"))
            .collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let id = copy(&db, COPIED, &[files(&paths)]);

        let shown = lines(&selected(&gadget, &id));

        assert_eq!(shown[1], format!("text {files_copied} files"));
        let listed = shown.iter().filter(|line| line.starts_with("fact f"));
        assert_eq!(listed.count(), 64);
        assert!(shown.contains(&rest.to_owned()), "{shown:?}");
    }
}

#[test]
fn a_files_entry_shows_its_finder_icon_as_its_preview() {
    let (gadget, db) = started();
    let id = copy(
        &db,
        COPIED,
        &[
            files(&["/tmp/x/a.txt"]),
            content(ClipFormat::Image(ImageFormat::Png), &png(32, 32)),
        ],
    );

    let shown = lines(&selected(&gadget, &id));

    assert_eq!(
        shown[..3],
        [
            format!("image {id}/image \"File icon\""),
            "text 1 file".to_owned(),
            "fact a.txt: /tmp/x".into(),
        ]
    );
    assert!(
        !shown.iter().any(|line| line.starts_with("fact Size")),
        "{shown:?}"
    );
}

#[test]
fn an_icon_too_large_for_the_host_to_draw_gives_way_to_the_file_icon() {
    let (gadget, db) = started();
    let id = copy(
        &db,
        COPIED,
        &[
            files(&["/tmp/x/a.txt"]),
            content(ClipFormat::Image(ImageFormat::Png), &png(32, 32)),
        ],
    );
    claim_size(&db, "image", MAX_STORED_IMAGE_BYTES + 1);

    assert_eq!(lines(&selected(&gadget, &id))[0], file_icon());
}

// =========================================================
// Images
// =========================================================

#[test]
fn an_image_names_its_stored_picture_and_its_size() {
    let (gadget, db) = started();
    let id = copy_image(&db, 800, 450);

    assert_eq!(
        lines(&selected(&gadget, &id)),
        [
            format!("image {id}/image \"Copied image\""),
            "divider".into(),
            "fact Type: Image".into(),
            "fact Copied: <time>".into(),
            "fact Size: 800 × 450".into(),
        ]
    );
}

#[test]
fn an_image_takes_the_full_width_at_its_own_aspect_and_shows_whole() {
    let (gadget, db) = started();
    let id = copy_image(&db, 800, 450);
    let session = selected(&gadget, &id);

    let frame = image_box(&session);

    assert_eq!(frame.sizing.size.width, Size::Fraction(1.0));
    assert_eq!(frame.sizing.max.width, Size::Auto, "no cap on the width");
    assert_eq!(frame.sizing.aspect, Some(800.0 / 450.0));
    let [Primitive::Image(image)] = &frame.children[..] else {
        panic!("the box holds the image, got {:?}", frame.children);
    };
    assert_eq!(image.fit, ImageFit::Contain);
    assert!(
        !frame.overflow.scrolls(),
        "the content's scroll area scrolls a tall image"
    );
}

#[test]
fn a_tall_image_past_the_narrowest_aspect_a_box_takes_fits_whole_into_it() {
    let (gadget, db) = started();
    let id = copy_image(&db, 40, 400);
    let session = selected(&gadget, &id);

    let frame = image_box(&session);

    assert_eq!(frame.sizing.aspect, Some(*ui::ASPECT.start()));
    let [Primitive::Image(image)] = &frame.children[..] else {
        panic!("the box holds the image, got {:?}", frame.children);
    };
    assert_eq!(image.fit, ImageFit::Contain);
}

#[test]
fn an_image_whose_size_cannot_be_read_gets_a_square_box_and_no_size() {
    let (gadget, db) = started();
    let id = copy(
        &db,
        COPIED,
        &[content(
            ClipFormat::Image(ImageFormat::Png),
            b"not a picture",
        )],
    );
    let session = selected(&gadget, &id);

    let shown = lines(&session);
    assert_eq!(shown[0], format!("image {id}/image \"Copied image\""));
    assert!(
        !shown.iter().any(|line| line.starts_with("fact Size")),
        "{shown:?}"
    );
    assert_eq!(image_box(&session).sizing.aspect, Some(1.0));
}

#[test]
fn an_image_too_large_for_the_host_to_draw_has_no_preview() {
    let (gadget, db) = started();
    let id = copy_image(&db, 800, 450);
    claim_size(&db, "image", MAX_STORED_IMAGE_BYTES);
    assert!(lines(&selected(&gadget, &id))[0].starts_with("image "));

    claim_size(&db, "image", MAX_STORED_IMAGE_BYTES + 1);

    assert_eq!(
        lines(&selected(&gadget, &id)),
        [
            "text No preview",
            "divider",
            "fact Type: Image",
            "fact Copied: <time>",
            "fact Size: 800 × 450",
        ]
    );
    assert!(Fakes::current().take_messages(Level::Warn).is_empty());
}

// =========================================================
// Failures
// =========================================================

#[test]
fn a_content_that_is_gone_shows_no_preview() {
    let (gadget, db) = started();
    let id = copy_image(&db, 800, 450);
    drop_blob(&db, &format!("{id}/image"));

    assert_eq!(lines(&selected(&gadget, &id))[0], "text No preview");
}

#[test]
fn a_selection_that_cannot_be_loaded_says_so_and_shows_no_detail() {
    let (gadget, db) = started();
    let id = copy_text(&db, COPIED, "apple");
    let mut session =
        testing::open::<HistoryView>(&gadget, OpenRequest::new("")).expect("the view opens");

    // The entry, its formats and its content, each in turn.
    for passes in 0..3 {
        Fakes::current().fail_sql_after(passes, SqlError::Other("injected".to_owned()));

        let cmd = session.select(Some(&id));

        let [effect] = &cmd.effects()[..] else {
            panic!("one message at statement {passes}, got {:?}", cmd.effects());
        };
        let effect = format!("{effect:?}");
        assert!(effect.contains("Loading the entry failed: "), "{effect}");
        assert!(effect.contains("injected"), "{effect}");
        assert_eq!(detail(&session), None);
    }
}
