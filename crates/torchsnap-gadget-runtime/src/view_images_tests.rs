// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const ONE: SessionId = SessionId(1);

fn held_of(picture: &Picture) -> &Arc<[u8]> {
    picture.held().expect("the intake holds the bytes")
}

/// The package paths of the pictures of an inline view.
fn paths_of(images: &HashMap<ImageSource, Picture>) -> Vec<&str> {
    images
        .keys()
        .map(|source| match source {
            ImageSource::Asset(path) => path.as_str(),
            other => panic!("a package file, got {other:?}"),
        })
        .collect()
}

fn held_at<'a>(images: &'a HashMap<ImageSource, Picture>, path: &str) -> &'a Arc<[u8]> {
    held_of(&images[&ImageSource::Asset(path.to_owned())])
}

fn bytes(content: &[u8]) -> Arc<[u8]> {
    Arc::from(content)
}

/// The images of a tree that shows a package file per path in `paths`.
fn asset_view(paths: &[String]) -> HashSet<ImageSource> {
    paths
        .iter()
        .map(|path| ImageSource::Asset(path.clone()))
        .collect()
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
    let preview: Arc<[u8]> = Arc::from(vec![7u8; MAX_IMAGE_BYTES as usize]);
    let before = HASHED.load(Ordering::SeqCst);

    let first = intake.take(
        ONE,
        vec![("preview".into(), Arc::clone(&preview))],
        None,
        &mut warnings,
    );
    let second = intake.take(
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
    assert!(Arc::ptr_eq(held_of(&first[0].1), held_of(&second[0].1)));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn an_image_over_8_mib_is_dropped_with_a_warning() {
    let intake = ImageIntake::default();
    let mut warnings = Vec::new();
    let large: Arc<[u8]> = Arc::from(vec![0u8; MAX_IMAGE_BYTES as usize + 1]);
    let images = intake.take(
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
    let first = intake.take(ONE, vec![("a".into(), bytes(b"same"))], None, &mut warnings);
    let second = intake.take(ONE, vec![("b".into(), bytes(b"same"))], None, &mut warnings);
    assert!(Arc::ptr_eq(held_of(&first[0].1), held_of(&second[0].1)));
}

#[test]
fn a_colliding_hash_never_swaps_one_image_for_another() {
    let intake = ImageIntake::default().with_hasher(|_| [0u8; 32]);
    let mut warnings = Vec::new();
    let first = intake.take(ONE, vec![("a".into(), bytes(b"one"))], None, &mut warnings);
    let second = intake.take(ONE, vec![("b".into(), bytes(b"two"))], None, &mut warnings);
    assert_eq!(&**held_of(&first[0].1), b"one");
    assert_eq!(&**held_of(&second[0].1), b"two");
    assert!(!Arc::ptr_eq(held_of(&first[0].1), held_of(&second[0].1)));
}

#[test]
fn the_package_files_a_tree_names_are_read_once_and_served_after() {
    let (files, read) = package(100);
    let intake = ImageIntake::new(Some(files), None);
    let tree = asset_view(&["img/a.png".to_owned()]);
    let mut warnings = Vec::new();
    for _ in 0..10 {
        let images = intake.take(ONE, Vec::new(), Some(&tree), &mut warnings);
        assert_eq!(
            images,
            [(
                ImageSource::Asset("img/a.png".into()),
                Picture::Held(bytes(&[3u8; 100]))
            )]
        );
    }
    let images = intake.take(ONE, Vec::new(), None, &mut warnings);
    assert_eq!(images.len(), 1, "a call without a tree keeps the held file");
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
    let intake = ImageIntake::new(Some(files), None);
    let paths: Vec<String> = (0..40).map(|n| format!("img/{n:02}.png")).collect();
    let tree = asset_view(&paths);
    let mut warnings = Vec::new();
    for _ in 0..10 {
        intake.take(ONE, Vec::new(), Some(&tree), &mut warnings);
    }
    assert!(
        read.load(Ordering::SeqCst) as u64 <= MAX_LIVE_IMAGE_BYTES,
        "{} bytes read",
        read.load(Ordering::SeqCst)
    );
}

#[test]
fn a_file_that_cannot_be_read_is_not_tried_again() {
    let (files, read) = package(10);
    let intake = ImageIntake::new(Some(files), None);
    let tree = asset_view(&["huge.png".to_owned(), "missing.png".to_owned()]);
    let mut warnings = Vec::new();
    for _ in 0..3 {
        let images = intake.take(ONE, Vec::new(), Some(&tree), &mut warnings);
        assert!(images.is_empty());
    }
    assert_eq!(warnings.len(), 2, "one warning per file: {warnings:?}");
    assert_eq!(read.load(Ordering::SeqCst), MAX_IMAGE_BYTES as usize + 1);
}

// ---- a search's inline view ------------------------------

/// The images of inline content with a picture per path in `paths` and
/// one by key.
fn inline_content(paths: &[&str]) -> Vec<ImageSource> {
    std::iter::once(ImageSource::Key("sent".into()))
        .chain(
            paths
                .iter()
                .map(|path| ImageSource::Asset((*path).to_owned())),
        )
        .collect()
}

/// `images` as the index lends them.
fn lent(images: &[ImageSource]) -> Vec<&ImageSource> {
    images.iter().collect()
}

#[test]
fn an_inline_reads_its_package_files_once_and_serves_them_after() {
    let (files, read) = package(100);
    let intake = ImageIntake::new(Some(files), None);
    let content = inline_content(&["img/a.png", "img/b.png"]);
    let mut warnings = Vec::new();
    for _ in 0..5 {
        let images = intake.inline_pictures(&lent(&content), &mut warnings);
        let mut paths = paths_of(&images);
        paths.sort_unstable();
        assert_eq!(paths, ["img/a.png", "img/b.png"], "no file for the key");
        assert_eq!(**held_at(&images, "img/a.png"), *bytes(&[3u8; 100]));
    }
    assert_eq!(read.load(Ordering::SeqCst), 200, "each file read once");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn an_inline_and_a_view_share_the_cache_of_package_files() {
    let (files, read) = package(100);
    let intake = ImageIntake::new(Some(files), None);
    let mut warnings = Vec::new();
    intake.take(
        ONE,
        Vec::new(),
        Some(&asset_view(&["img/a.png".to_owned()])),
        &mut warnings,
    );
    let images = intake.inline_pictures(&lent(&inline_content(&["img/a.png"])), &mut warnings);
    assert_eq!(images.len(), 1);
    assert_eq!(read.load(Ordering::SeqCst), 100, "the inline took no read");
}

#[test]
fn a_new_intake_reads_the_package_files_of_an_inline_afresh() {
    let content = inline_content(&["img/a.png"]);
    let mut warnings = Vec::new();
    let (before, _) = package(10);
    let images =
        ImageIntake::new(Some(before), None).inline_pictures(&lent(&content), &mut warnings);
    assert_eq!(held_at(&images, "img/a.png").len(), 10);

    // A reload brings a new intake, which reads the new package.
    let (after, read) = package(20);
    let images =
        ImageIntake::new(Some(after), None).inline_pictures(&lent(&content), &mut warnings);
    assert_eq!(held_at(&images, "img/a.png").len(), 20);
    assert_eq!(read.load(Ordering::SeqCst), 20);
}

#[test]
fn an_inline_file_over_8_mib_is_dropped_with_a_warning_once() {
    let (files, read) = package(10);
    let intake = ImageIntake::new(Some(files), None);
    let content = inline_content(&["huge.png", "img/a.png"]);
    let mut warnings = Vec::new();
    for _ in 0..3 {
        let images = intake.inline_pictures(&lent(&content), &mut warnings);
        assert_eq!(paths_of(&images), ["img/a.png"]);
    }
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("\"huge.png\""), "{}", warnings[0]);
    assert_eq!(
        read.load(Ordering::SeqCst),
        MAX_IMAGE_BYTES as usize + 1 + 10
    );
}

#[test]
fn an_inline_reads_no_more_than_the_live_budget() {
    let size = (7.9 * 1024.0 * 1024.0) as usize;
    let (files, read) = package(size);
    let intake = ImageIntake::new(Some(files), None);
    let paths: Vec<String> = (0..40).map(|n| format!("img/{n:02}.png")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut warnings = Vec::new();
    let images = intake.inline_pictures(&lent(&inline_content(&paths)), &mut warnings);
    assert!(!images.is_empty());
    assert!(
        read.load(Ordering::SeqCst) as u64 <= MAX_LIVE_IMAGE_BYTES,
        "{} bytes read",
        read.load(Ordering::SeqCst)
    );
}

#[test]
fn a_path_outside_the_package_is_never_read() {
    let (files, read) = package(10);
    let intake = ImageIntake::new(Some(files), None);
    let tree = asset_view(&["a\\b.png".to_owned(), "x:y.png".to_owned()]);
    let mut warnings = Vec::new();
    let images = intake.take(ONE, Vec::new(), Some(&tree), &mut warnings);
    assert!(images.is_empty());
    assert_eq!(read.load(Ordering::SeqCst), 0);
    assert_eq!(warnings.len(), 2);
}

#[test]
fn a_file_the_newest_tree_no_longer_names_is_let_go() {
    let (files, _) = package(10);
    let intake = ImageIntake::new(Some(files), None);
    let mut warnings = Vec::new();
    intake.take(
        ONE,
        Vec::new(),
        Some(&asset_view(&["a.png".into()])),
        &mut warnings,
    );
    let images = intake.take(
        ONE,
        Vec::new(),
        Some(&asset_view(&["b.png".into()])),
        &mut warnings,
    );
    assert_eq!(
        images,
        [(
            ImageSource::Asset("b.png".into()),
            Picture::Held(bytes(&[3u8; 10]))
        )]
    );
}

#[test]
fn a_closed_session_holds_nothing() {
    let (files, _) = package(10);
    let intake = ImageIntake::new(Some(files), None);
    let mut warnings = Vec::new();
    intake.take(
        ONE,
        Vec::new(),
        Some(&asset_view(&["a.png".into()])),
        &mut warnings,
    );
    intake.forget(ONE);
    let images = intake.take(ONE, Vec::new(), None, &mut warnings);
    assert!(images.is_empty());
}

fn file(n: usize, size: usize) -> (String, Arc<[u8]>) {
    (format!("img/{n}.png"), Arc::from(vec![0u8; size]))
}

#[test]
fn the_cache_drops_its_oldest_file_past_the_count() {
    let mut files = VecDeque::new();
    for n in 0..=MAX_CACHE_FILES {
        let (path, content) = file(n, 1);
        cache(&mut files, &path, &content);
    }
    assert_eq!(files.len(), MAX_CACHE_FILES);
    assert_eq!(files.front().expect("entries").0, "img/1.png");
    assert_eq!(
        files.back().expect("entries").0,
        format!("img/{MAX_CACHE_FILES}.png")
    );
}

#[test]
fn the_cache_drops_old_files_past_its_bytes_but_keeps_the_newest() {
    let mut files = VecDeque::new();
    let (path, content) = file(0, MAX_CACHE_BYTES / 2 + 1);
    cache(&mut files, &path, &content);
    let (path, content) = file(1, MAX_CACHE_BYTES / 2 + 1);
    cache(&mut files, &path, &content);
    assert_eq!(
        files
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        ["img/1.png"]
    );

    let (path, content) = file(2, MAX_CACHE_BYTES + 1);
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

// =========================================================
// Stored blobs
// =========================================================

/// The blobs of a database that answers each open with `answer`, counting
/// the opens.
fn blobs(
    answer: impl Fn(&str) -> Result<Option<Arc<dyn Blob>>, ReadError> + Send + Sync + 'static,
) -> (OpenBlob, Arc<AtomicUsize>) {
    let opens = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&opens);
    let open: OpenBlob = Arc::new(move |key, _bounds| {
        counted.fetch_add(1, Ordering::SeqCst);
        answer(key)
    });
    (open, opens)
}

fn small() -> Result<Option<Arc<dyn Blob>>, ReadError> {
    Ok(Some(Arc::new(SizedBlob(3))))
}

/// The pictures of a tree that shows the blob under `key`.
fn blob_view(key: &str) -> HashSet<ImageSource> {
    HashSet::from([ImageSource::Blob(key.to_owned())])
}

/// One call of `session` that sent a tree showing the blob `key`.
fn show(
    intake: &ImageIntake,
    session: SessionId,
    key: &str,
    warnings: &mut Vec<String>,
) -> Option<Picture> {
    intake
        .take(session, Vec::new(), Some(&blob_view(key)), warnings)
        .pop()
        .map(|(_, picture)| picture)
}

#[test]
fn a_blob_opened_once_keeps_its_handle_for_calls_sessions_and_inlines() {
    let (open, opens) = blobs(|_| small());
    let intake = ImageIntake::new(None, Some(open));
    let mut warnings = Vec::new();

    let first = show(&intake, ONE, "a", &mut warnings).expect("opens");
    let again = show(&intake, ONE, "a", &mut warnings).expect("held");
    let without_tree = intake.take(ONE, Vec::new(), None, &mut warnings);
    let other = show(&intake, SessionId(2), "a", &mut warnings).expect("held");
    let source = ImageSource::Blob("a".to_owned());
    let inline = intake.inline_pictures(&[&source], &mut warnings);

    assert_eq!(opens.load(Ordering::SeqCst), 1);
    assert_eq!(first, again);
    assert_eq!(without_tree, [(source.clone(), first.clone())]);
    assert_eq!(first, other);
    assert_eq!(inline.get(&source), Some(&first));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_missing_blob_is_warned_about_once_and_shows_once_stored() {
    let stored = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let looked = Arc::clone(&stored);
    let (open, _) = blobs(move |_| {
        if looked.load(Ordering::SeqCst) {
            small()
        } else {
            Ok(None)
        }
    });
    let intake = ImageIntake::new(None, Some(open));
    let mut warnings = Vec::new();

    assert!(show(&intake, ONE, "a", &mut warnings).is_none());
    assert!(show(&intake, ONE, "a", &mut warnings).is_none());
    stored.store(true, Ordering::SeqCst);

    assert!(show(&intake, ONE, "a", &mut warnings).is_some());
    assert_eq!(
        warnings,
        ["A picture shows the placeholder: its blob \"a\" is not stored"]
    );
}

#[test]
fn an_open_that_runs_out_of_time_warns_of_nothing_and_is_tried_again() {
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let still_busy = Arc::clone(&busy);
    let (open, _) = blobs(move |_| {
        if still_busy.load(Ordering::SeqCst) {
            Err(ReadError::Stopped)
        } else {
            small()
        }
    });
    let intake = ImageIntake::new(None, Some(open));
    let mut warnings = Vec::new();

    assert!(show(&intake, ONE, "a", &mut warnings).is_none());
    busy.store(false, Ordering::SeqCst);

    assert!(show(&intake, ONE, "a", &mut warnings).is_some());
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_blob_over_64_mib_is_refused_without_a_read() {
    // `SizedBlob` panics when it is read.
    let (open, _) = blobs(|_| Ok(Some(Arc::new(SizedBlob(MAX_STORED_IMAGE_BYTES + 1)))));
    let intake = ImageIntake::new(None, Some(open));
    let mut warnings = Vec::new();

    assert!(show(&intake, ONE, "a", &mut warnings).is_none());
    assert!(
        warnings.len() == 1 && warnings[0].contains("64 MiB"),
        "{warnings:?}"
    );
}

#[test]
fn an_open_that_waits_holds_up_no_other_session() {
    let (opening, is_opening) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let gate = Mutex::new((opening, released));
    let (open, _) = blobs(move |_| {
        let (opening, released) = &*gate.lock().expect("not poisoned");
        opening.send(()).expect("the test waits");
        released.recv().expect("the test releases the open");
        small()
    });
    let intake = Arc::new(ImageIntake::new(None, Some(open)));
    let waiting = Arc::clone(&intake);
    let waits = std::thread::spawn(move || show(&waiting, ONE, "a", &mut Vec::new()));
    is_opening.recv().expect("the open began");

    let (taken, was_taken) = std::sync::mpsc::channel();
    let other = Arc::clone(&intake);
    std::thread::spawn(move || {
        let sent = vec![("b".to_owned(), bytes(b"png"))];
        let images = other.take(SessionId(2), sent, None, &mut Vec::new());
        taken.send(images.len()).expect("the test waits");
    });

    // The limit only ends a test whose second call hangs behind the first.
    assert_eq!(
        was_taken.recv_timeout(std::time::Duration::from_secs(10)),
        Ok(1)
    );
    release.send(()).expect("the open waits");
    assert!(waits.join().expect("the first call ends").is_some());
}

#[test]
fn the_reported_keys_start_over_once_1024_are_remembered() {
    let (open, _) = blobs(|_| Ok(None));
    let intake = ImageIntake::new(None, Some(open));
    let mut warnings = Vec::new();
    show(&intake, ONE, "first", &mut warnings);
    for number in 1..1024 {
        show(&intake, ONE, &number.to_string(), &mut warnings);
    }
    show(&intake, ONE, "first", &mut warnings);
    assert_eq!(warnings.len(), 1024, "all are remembered");

    show(&intake, ONE, "one more", &mut warnings);
    show(&intake, ONE, "first", &mut warnings);

    assert_eq!(warnings.len(), 1026);
}

#[test]
fn the_blobs_of_a_call_are_opened_under_one_deadline_of_a_second() {
    let deadlines = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&deadlines);
    let open: OpenBlob = Arc::new(move |_, bounds| {
        recorded.lock().expect("not poisoned").push(bounds.deadline);
        small()
    });
    let intake = ImageIntake::new(None, Some(open));
    let named = HashSet::from(["a", "b"].map(|key| ImageSource::Blob(key.to_owned())));

    let before = Instant::now();
    intake.take(ONE, Vec::new(), Some(&named), &mut Vec::new());
    let after = Instant::now();

    let deadlines = deadlines.lock().expect("not poisoned");
    let second = std::time::Duration::from_secs(1);
    assert_eq!(deadlines.len(), 2);
    assert_eq!(deadlines[0], deadlines[1]);
    assert!(deadlines[0] >= before + second && deadlines[0] <= after + second);
}
