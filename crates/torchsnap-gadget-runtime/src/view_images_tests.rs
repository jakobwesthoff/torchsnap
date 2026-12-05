// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use torchsnap_gadget_ui_host::model;
use torchsnap_gadget_ui_host::model::Icons;

use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui_host::ValidateContent as _;
use torchsnap_gadget_ui_host::ValidateView as _;

const ONE: SessionId = SessionId(1);

fn bytes(content: &[u8]) -> Arc<[u8]> {
    Arc::from(content)
}

fn view(node: ui::Node<String>) -> ValidView<EntryIcon> {
    node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
        .expect("a valid view")
        .value
}

fn asset_view(paths: &[String]) -> ValidView<EntryIcon> {
    let mut stack = ui::vstack::<String>();
    for path in paths {
        stack = stack.child(ui::image(
            ui::ImageRef::asset(path.as_str()),
            ui::Alt::decorative(),
        ));
    }
    view(stack.into())
}

/// A package of files of `size` bytes, counting what it reads.
fn package(size: usize) -> (AssetFiles, Arc<AtomicUsize>) {
    let read = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&read);
    let files: AssetFiles = Arc::new(move |path: &str, cap: u64| {
        if path.starts_with("missing") {
            anyhow::bail!("no such file");
        }
        let length = if path.starts_with("huge") {
            cap as usize + 1
        } else {
            size
        };
        let taken = length.min(cap as usize + 1);
        counted.fetch_add(taken, Ordering::SeqCst);
        anyhow::ensure!(length as u64 <= cap, "`{path}` exceeds the limit");
        Ok(vec![3u8; length])
    });
    (files, read)
}

static HASHED: AtomicUsize = AtomicUsize::new(0);

/// Hashes as the intake does and counts the calls.
fn counting_hash(bytes: &[u8]) -> [u8; 32] {
    HASHED.fetch_add(1, Ordering::SeqCst);
    blake3_hash(bytes)
}

#[test]
fn a_preview_sent_again_unchanged_is_not_hashed_again() {
    let intake = ImageIntake::default().with_hasher(counting_hash);
    let mut warnings = Vec::new();
    let preview: Arc<[u8]> = Arc::from(vec![7u8; IMAGE_BYTES as usize]);
    let before = HASHED.load(Ordering::SeqCst);

    let (first, _) = intake.take(
        ONE,
        vec![("preview".into(), Arc::clone(&preview))],
        None,
        &mut warnings,
    );
    let (second, _) = intake.take(
        ONE,
        vec![("preview".into(), Arc::clone(&preview))],
        None,
        &mut warnings,
    );

    assert_eq!(
        HASHED.load(Ordering::SeqCst) - before,
        1,
        "the unchanged preview was hashed again"
    );
    assert!(Arc::ptr_eq(&first[0].1, &second[0].1));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn an_image_over_8_mib_is_dropped_with_a_warning() {
    let intake = ImageIntake::default();
    let mut warnings = Vec::new();
    let large: Arc<[u8]> = Arc::from(vec![0u8; IMAGE_BYTES as usize + 1]);
    let (images, _) = intake.take(
        ONE,
        vec![("big".into(), large), ("small".into(), bytes(b"png"))],
        None,
        &mut warnings,
    );
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].0, ImageSource::Key("small".into()));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("\"big\""), "{}", warnings[0]);
}

#[test]
fn equal_bytes_under_two_keys_share_one_allocation() {
    let intake = ImageIntake::default();
    let mut warnings = Vec::new();
    let (first, _) = intake.take(ONE, vec![("a".into(), bytes(b"same"))], None, &mut warnings);
    let (second, _) = intake.take(ONE, vec![("b".into(), bytes(b"same"))], None, &mut warnings);
    assert!(Arc::ptr_eq(&first[0].1, &second[0].1));
}

#[test]
fn a_colliding_hash_never_swaps_one_image_for_another() {
    let intake = ImageIntake::default().with_hasher(|_| [0u8; 32]);
    let mut warnings = Vec::new();
    let (first, _) = intake.take(ONE, vec![("a".into(), bytes(b"one"))], None, &mut warnings);
    let (second, _) = intake.take(ONE, vec![("b".into(), bytes(b"two"))], None, &mut warnings);
    assert_eq!(&*first[0].1, b"one");
    assert_eq!(&*second[0].1, b"two");
    assert!(!Arc::ptr_eq(&first[0].1, &second[0].1));
}

#[test]
fn the_package_files_a_tree_names_are_read_once_and_served_after() {
    let (files, read) = package(100);
    let intake = ImageIntake::new(Some(files));
    let tree = asset_view(&["img/a.png".to_owned()]);
    let mut warnings = Vec::new();
    for _ in 0..10 {
        let (images, named) = intake.take(ONE, Vec::new(), Some(&tree), &mut warnings);
        assert_eq!(
            images,
            [(ImageSource::Asset("img/a.png".into()), bytes(&[3u8; 100]))]
        );
        assert!(
            named
                .expect("a tree")
                .contains(&ImageSource::Asset("img/a.png".into()))
        );
    }
    let (images, named) = intake.take(ONE, Vec::new(), None, &mut warnings);
    assert_eq!(images.len(), 1, "a call without a tree keeps the held file");
    assert!(named.is_none());
    assert_eq!(read.load(Ordering::SeqCst), 100);

    // Another session of the gadget finds it in the cache.
    intake.take(SessionId(2), Vec::new(), Some(&tree), &mut warnings);
    assert_eq!(read.load(Ordering::SeqCst), 100);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn package_reads_stop_at_the_live_budget() {
    let size = (7.9 * 1024.0 * 1024.0) as usize;
    let (files, read) = package(size);
    let intake = ImageIntake::new(Some(files));
    let paths: Vec<String> = (0..40).map(|n| format!("img/{n:02}.png")).collect();
    let tree = asset_view(&paths);
    let mut warnings = Vec::new();
    for _ in 0..10 {
        intake.take(ONE, Vec::new(), Some(&tree), &mut warnings);
    }
    assert!(
        read.load(Ordering::SeqCst) as u64 <= LIVE_IMAGE_BYTES,
        "{} bytes read",
        read.load(Ordering::SeqCst)
    );
}

#[test]
fn a_file_that_cannot_be_read_is_not_tried_again() {
    let (files, read) = package(10);
    let intake = ImageIntake::new(Some(files));
    let tree = asset_view(&["huge.png".to_owned(), "missing.png".to_owned()]);
    let mut warnings = Vec::new();
    for _ in 0..3 {
        let (images, _) = intake.take(ONE, Vec::new(), Some(&tree), &mut warnings);
        assert!(images.is_empty());
    }
    assert_eq!(warnings.len(), 2, "one warning per file: {warnings:?}");
    assert_eq!(read.load(Ordering::SeqCst), IMAGE_BYTES as usize + 1);
}

// ---- a search's inline view ------------------------------

/// Inline content of a picture per path in `paths` and one by key.
fn inline_content(paths: &[&str]) -> ValidNode<EntryIcon> {
    let mut stack = ui::vstack::<torchsnap_gadget_ui::Never>()
        .child(ui::image(ui::ImageRef::key("sent"), ui::Alt::decorative()));
    for path in paths {
        stack = stack.child(ui::image(ui::ImageRef::asset(*path), ui::Alt::decorative()));
    }
    model::Content::from(stack)
        .validate_resolving(&mut Icons::new(|_| None))
        .expect("valid inline content")
        .value
}

#[test]
fn an_inline_reads_its_package_files_once_and_serves_them_after() {
    let (files, read) = package(100);
    let intake = ImageIntake::new(Some(files));
    let content = inline_content(&["img/a.png", "img/b.png"]);
    let mut warnings = Vec::new();
    for _ in 0..5 {
        let images = intake.inline_files(&content, &mut warnings);
        let mut paths: Vec<&str> = images.keys().map(String::as_str).collect();
        paths.sort_unstable();
        assert_eq!(paths, ["img/a.png", "img/b.png"], "no file for the key");
        assert_eq!(images["img/a.png"], bytes(&[3u8; 100]));
    }
    assert_eq!(read.load(Ordering::SeqCst), 200, "each file read once");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn an_inline_and_a_view_share_the_cache_of_package_files() {
    let (files, read) = package(100);
    let intake = ImageIntake::new(Some(files));
    let mut warnings = Vec::new();
    intake.take(
        ONE,
        Vec::new(),
        Some(&asset_view(&["img/a.png".to_owned()])),
        &mut warnings,
    );
    let images = intake.inline_files(&inline_content(&["img/a.png"]), &mut warnings);
    assert_eq!(images.len(), 1);
    assert_eq!(read.load(Ordering::SeqCst), 100, "the inline took no read");
}

#[test]
fn a_new_intake_reads_the_package_files_of_an_inline_afresh() {
    let content = inline_content(&["img/a.png"]);
    let mut warnings = Vec::new();
    let (before, _) = package(10);
    let images = ImageIntake::new(Some(before)).inline_files(&content, &mut warnings);
    assert_eq!(images["img/a.png"].len(), 10);

    // A reload brings a new intake, which reads the new package.
    let (after, read) = package(20);
    let images = ImageIntake::new(Some(after)).inline_files(&content, &mut warnings);
    assert_eq!(images["img/a.png"].len(), 20);
    assert_eq!(read.load(Ordering::SeqCst), 20);
}

#[test]
fn an_inline_file_over_8_mib_is_dropped_with_a_warning_once() {
    let (files, read) = package(10);
    let intake = ImageIntake::new(Some(files));
    let content = inline_content(&["huge.png", "img/a.png"]);
    let mut warnings = Vec::new();
    for _ in 0..3 {
        let images = intake.inline_files(&content, &mut warnings);
        assert_eq!(images.keys().collect::<Vec<_>>(), ["img/a.png"]);
    }
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("\"huge.png\""), "{}", warnings[0]);
    assert_eq!(read.load(Ordering::SeqCst), IMAGE_BYTES as usize + 1 + 10);
}

#[test]
fn an_inline_reads_no_more_than_the_live_budget() {
    let size = (7.9 * 1024.0 * 1024.0) as usize;
    let (files, read) = package(size);
    let intake = ImageIntake::new(Some(files));
    let paths: Vec<String> = (0..40).map(|n| format!("img/{n:02}.png")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut warnings = Vec::new();
    let images = intake.inline_files(&inline_content(&paths), &mut warnings);
    assert!(!images.is_empty());
    assert!(
        read.load(Ordering::SeqCst) as u64 <= LIVE_IMAGE_BYTES,
        "{} bytes read",
        read.load(Ordering::SeqCst)
    );
}

#[test]
fn a_path_outside_the_package_is_never_read() {
    let (files, read) = package(10);
    let intake = ImageIntake::new(Some(files));
    let tree = asset_view(&["a\\b.png".to_owned(), "x:y.png".to_owned()]);
    let mut warnings = Vec::new();
    let (images, _) = intake.take(ONE, Vec::new(), Some(&tree), &mut warnings);
    assert!(images.is_empty());
    assert_eq!(read.load(Ordering::SeqCst), 0);
    assert_eq!(warnings.len(), 2);
}

#[test]
fn a_file_the_newest_tree_no_longer_names_is_let_go() {
    let (files, _) = package(10);
    let intake = ImageIntake::new(Some(files));
    let mut warnings = Vec::new();
    intake.take(
        ONE,
        Vec::new(),
        Some(&asset_view(&["a.png".into()])),
        &mut warnings,
    );
    let (images, _) = intake.take(
        ONE,
        Vec::new(),
        Some(&asset_view(&["b.png".into()])),
        &mut warnings,
    );
    assert_eq!(
        images,
        [(ImageSource::Asset("b.png".into()), bytes(&[3u8; 10]))]
    );
}

#[test]
fn a_closed_session_holds_nothing() {
    let (files, _) = package(10);
    let intake = ImageIntake::new(Some(files));
    let mut warnings = Vec::new();
    intake.take(
        ONE,
        Vec::new(),
        Some(&asset_view(&["a.png".into()])),
        &mut warnings,
    );
    intake.forget(ONE);
    let (images, _) = intake.take(ONE, Vec::new(), None, &mut warnings);
    assert!(images.is_empty());
}

#[test]
fn named_keys_reach_cells_details_and_scrolls() {
    let grid = ui::grid::<String>("Shots", ui::CellSize::Small, ui::Aspect::Square).item(
        ui::item("s", "Shot").cell(ui::Cell::image(
            ui::ImageRef::key("cell"),
            ui::Alt::decorative(),
        )),
    );
    let detail = ui::detail(
        "s",
        ui::scroll(
            "d",
            ui::image(ui::ImageRef::asset("detail.png"), ui::Alt::text("Detail")),
        ),
    );
    let named = named_keys(&view(ui::with_detail(grid, Some(detail)).into()));
    let expected: HashSet<ImageSource> = [
        ImageSource::Key("cell".into()),
        ImageSource::Asset("detail.png".into()),
    ]
    .into_iter()
    .collect();
    assert_eq!(named, expected);
}

#[test]
fn named_keys_reach_into_a_group() {
    let group = ui::group::<String>("Photos")
        .child(ui::image(ui::ImageRef::key("photo"), ui::Alt::decorative()));
    let named = named_keys(&view(ui::vstack().child(group).into()));
    assert_eq!(named, HashSet::from([ImageSource::Key("photo".into())]));
}

#[test]
fn named_keys_reach_the_content_pane_of_a_split() {
    let list = ui::list::<String>("L").item(ui::item("a", "A"));
    let split = ui::split(
        ui::Share::TwoFifths,
        list,
        ui::image(ui::ImageRef::key("pane"), ui::Alt::decorative()),
    );
    let named = named_keys(&view(split.into()));
    assert_eq!(named, HashSet::from([ImageSource::Key("pane".into())]));
}

fn file(n: usize, size: usize) -> (String, Arc<[u8]>) {
    (format!("img/{n}.png"), Arc::from(vec![0u8; size]))
}

#[test]
fn the_cache_drops_its_oldest_file_past_the_count() {
    let mut files = VecDeque::new();
    for n in 0..=CACHE_FILES {
        let (path, content) = file(n, 1);
        cache(&mut files, &path, &content);
    }
    assert_eq!(files.len(), CACHE_FILES);
    assert_eq!(files.front().expect("entries").0, "img/1.png");
    assert_eq!(
        files.back().expect("entries").0,
        format!("img/{CACHE_FILES}.png")
    );
}

#[test]
fn the_cache_drops_old_files_past_its_bytes_but_keeps_the_newest() {
    let mut files = VecDeque::new();
    let (path, content) = file(0, CACHE_BYTES / 2 + 1);
    cache(&mut files, &path, &content);
    let (path, content) = file(1, CACHE_BYTES / 2 + 1);
    cache(&mut files, &path, &content);
    assert_eq!(
        files
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        ["img/1.png"]
    );

    let (path, content) = file(2, CACHE_BYTES + 1);
    cache(&mut files, &path, &content);
    assert_eq!(
        files
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        ["img/2.png"],
        "a single file over the budget stays as the newest entry"
    );
}
