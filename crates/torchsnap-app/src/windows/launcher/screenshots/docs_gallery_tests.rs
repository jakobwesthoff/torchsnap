// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gallery shows only trees a gadget may send: a tree the host's check
//! refuses fails the scene instead of becoming a picture.

use super::*;

/// A scene whose view is `tree`, opened by the prefix `bad `.
fn scene_of(tree: fn() -> Tree) -> GalleryScene {
    GalleryScene::new("refused", "bad ", "bad ", tree)
}

/// A `div` that holds nothing, under `key`.
fn keyed(key: &str) -> Tree {
    Tree::from(DivProps {
        key: Some(key.to_owned()),
        ..DivProps::default()
    })
}

/// A column with `children`, the root a view's tree must have.
fn view_of(children: Vec<Tree>) -> Tree {
    stacked(0.0, children)
}

fn duplicate_keys() -> Tree {
    view_of(vec![keyed("same"), keyed("same")])
}

fn overlong_key() -> Tree {
    view_of(vec![keyed(&"k".repeat(5_000))])
}

#[test]
#[ignore = "renders a picture; `just docs-gallery` runs it"]
#[should_panic(expected = "used by an earlier sibling")]
fn docs_gallery_refuses_two_siblings_under_one_key() {
    picture(WindowAppearance::Light, &scene_of(duplicate_keys));
}

#[test]
#[ignore = "renders a picture; `just docs-gallery` runs it"]
#[should_panic(expected = "a key is 1 to")]
fn docs_gallery_refuses_a_key_over_the_limit() {
    picture(WindowAppearance::Light, &scene_of(overlong_key));
}

#[test]
fn a_tree_a_gadget_may_send_passes_the_check() {
    let tree = view_of(vec![keyed("first"), keyed("second")]);
    assert!(checked_with_markdown(&tree).is_ok());
}

#[test]
fn the_check_names_the_duplicate_key_in_its_refusal() {
    let Err(refusal) = checked_with_markdown(&duplicate_keys()) else {
        panic!("two siblings under one key are refused");
    };
    assert!(
        refusal.contains("the key \"same\" is used by an earlier sibling"),
        "{refusal}"
    );
}

#[test]
fn the_check_names_the_key_limit_in_its_refusal() {
    let Err(refusal) = checked_with_markdown(&overlong_key()) else {
        panic!("a key over the limit is refused");
    };
    assert!(refusal.contains("a key is 1 to"), "{refusal}");
}

// =========================================================
// The figure
// =========================================================

/// The alpha channel of `image`, row by row.
fn alpha_of(image: &RgbaImage) -> Vec<u8> {
    image.pixels().map(|pixel| pixel[3]).collect()
}

#[test]
fn the_default_figure_is_the_plain_snappy_in_the_centre() {
    let figure = Figure::load(FigureSpec::DEFAULT);

    assert_eq!(figure.prepared.variant, ORIGINAL);
    assert_eq!(figure.prepared.mode, MascotMode::Center);
    assert_eq!(figure.prepared.file_size, 384);
    assert_eq!(figure.placement.anchor_from_right, None);
}

#[test]
fn a_figure_takes_the_variant_it_is_given_with_its_facts() {
    let figure = Figure::load(FigureSpec::new("dino-kigurumi", MascotMode::Center));

    assert_eq!(figure.prepared.variant, "dino-kigurumi");
    let info = figure
        .prepared
        .info
        .as_ref()
        .expect("the export knows the variant");
    assert_eq!(info.character, "dino-kigurumi");
}

#[test]
fn a_sidekick_figure_is_half_size_and_stands_at_the_right_edge() {
    let figure = Figure::load(FigureSpec::new(ORIGINAL, MascotMode::Sidekick));

    assert_eq!(figure.prepared.mode, MascotMode::Sidekick);
    assert_eq!(figure.placement.size, 96.0);
    assert_eq!(figure.prepared.file_size, 192);
    assert!(figure.placement.left > CARD_WIDTH / 2.0);
    assert!(figure.placement.anchor_from_right.is_some());
}

#[test]
fn the_pixels_of_a_figure_lie_where_the_launcher_draws_its_image() {
    for mode in [MascotMode::Center, MascotMode::Sidekick] {
        let figure = Figure::load(FigureSpec::new(ORIGINAL, mode));
        let drawn = torchsnap_ui::image::rgba_from_render_image(&figure.prepared.image)
            .expect("the decoded image has a frame");

        assert_eq!(
            alpha_of(&figure.pixels),
            alpha_of(&drawn),
            "{mode:?}: the pixels differ from the drawn image"
        );
    }
}

#[test]
fn the_figure_the_sidekick_mirrors_is_not_symmetric() {
    // The mirror test above proves nothing for a figure that looks the
    // same flipped.
    let figure = Figure::load(FigureSpec::new(ORIGINAL, MascotMode::Sidekick));
    let flipped = image::imageops::flip_horizontal(&figure.pixels);

    assert_ne!(alpha_of(&figure.pixels), alpha_of(&flipped));
}

// =========================================================
// The rows scenes
// =========================================================

/// The messages a search of `backend` sends.
fn search_messages(backend: &rows::RowsBackend) -> Vec<SearchMessage> {
    let messages = Arc::new(std::sync::Mutex::new(Vec::new()));
    let in_sink = Arc::clone(&messages);
    let _handle = backend.search(
        "any".into(),
        Box::new(move |message| {
            in_sink
                .lock()
                .expect("the sink holds the lock alone")
                .push(message)
        }),
    );
    std::mem::take(&mut *messages.lock().expect("the search is done"))
}

fn row_of(title: &str) -> SourcedEntry {
    SourcedEntry {
        source: gid("fixture"),
        id: title.into(),
        title: title.into(),
        subtitle: None,
        icon: Some(Icon::AssetIcon(format!("{title}.png"))),
        score: 1,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: Vec::new(),
    }
}

fn png(format_bytes: &[u8]) -> IconBytes {
    IconBytes {
        format: crate::ports::launcher::IconFormat::Png,
        bytes: format_bytes.to_vec(),
    }
}

#[test]
fn the_rows_backend_answers_every_query_with_its_rows() {
    let backend = rows::RowsBackend::new(vec![row_of("Safari"), row_of("Notes")], []);

    let messages = search_messages(&backend);

    let [SearchMessage::Results { entries, .. }, SearchMessage::Done] = messages.as_slice() else {
        panic!("a search sends its rows and then Done: {messages:?}");
    };
    let titles: Vec<_> = entries.iter().map(|entry| entry.title.as_str()).collect();
    assert_eq!(titles, ["Safari", "Notes"]);
}

#[test]
fn the_rows_backend_serves_the_icon_pictures_of_its_table() {
    let backend = rows::RowsBackend::new(Vec::new(), [("Safari.png", png(b"safari"))]);

    let served = backend.icon_bytes(&Icon::AssetIcon("Safari.png".into()));

    assert_eq!(served.expect("the table holds the icon").bytes, b"safari");
}

#[test]
fn the_rows_backend_serves_no_picture_for_an_icon_outside_its_table() {
    let backend = rows::RowsBackend::new(Vec::new(), [("Safari.png", png(b"safari"))]);

    assert!(
        backend
            .icon_bytes(&Icon::AssetIcon("Notes.png".into()))
            .is_none()
    );
    assert!(
        backend
            .icon_bytes(&Icon::HeroIcon("globe-alt".into()))
            .is_none()
    );
}

#[test]
fn the_rows_backend_routes_every_query_to_the_plain_launcher() {
    let backend = rows::RowsBackend::new(Vec::new(), []);

    for query in ["", "=1+1", ":smile", "notes x"] {
        assert!(
            matches!(backend.route(query), crate::ports::launcher::Route::Plain),
            "{query:?} opened a view"
        );
    }
}
