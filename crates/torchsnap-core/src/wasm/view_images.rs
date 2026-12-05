// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The images of a view call
//
// A view's call brings image bytes beside its tree, and its tree names
// files of the gadget's package. Before the lane takes the answer, the
// target checks the bytes, shares equal bytes, and reads the package
// files the tree names. This runs on the drain outside the lane's lock;
// the lane then only admits the results against its budget.
// =========================================================

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use torchsnap_gadget_ui::limits::{IMAGE_BYTES, LIVE_IMAGE_BYTES};
use torchsnap_gadget_ui::model::{ImageSource, ValidKind, ValidNode, ValidPane, ValidView};

use crate::commands::types::EntryIcon;
use crate::views::{SessionId, StoreKey};

/// Reads a file of the gadget's package, refusing one longer than the cap.
pub(crate) type AssetFiles = Arc<dyn Fn(&str, u64) -> anyhow::Result<Vec<u8>> + Send + Sync>;

/// The images one call brought, each under its store key.
pub(crate) type TakenImages = Vec<(StoreKey, Arc<[u8]>)>;

/// The images a valid tree names.
pub(crate) type NamedImages = HashSet<StoreKey>;

/// One session's bytes by content hash.
type ContentIndex = HashMap<[u8; 32], Vec<Weak<[u8]>>>;

/// The most package files the cache keeps, and their bytes together.
const CACHE_FILES: usize = 16;
const CACHE_BYTES: usize = 32 * 1024 * 1024;

/// What a content hash is: 32 bytes of blake3, or a test's own function.
type Hasher = fn(&[u8]) -> [u8; 32];

fn blake3_hash(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

/// An image a call sent under a key: the allocation it came in, and the one
/// the intake handed on for it.
type SentImage = (Weak<[u8]>, Weak<[u8]>);

/// Takes the images of a gadget's view calls.
pub(crate) struct ImageIntake {
    hash: Hasher,
    assets: Option<AssetFiles>,
    state: Mutex<IntakeState>,
}

#[derive(Default)]
struct IntakeState {
    /// Per session: the bytes it holds by content hash, so equal bytes
    /// under two keys share one allocation. Weak, as the lane decides what
    /// stays.
    content: HashMap<SessionId, ContentIndex>,
    /// Per session and key: the allocation a call sent last and the one the
    /// intake handed on for it. A native view sends the same allocation on
    /// every call while an image is unchanged; it is not hashed again.
    sent: HashMap<SessionId, HashMap<String, SentImage>>,
    /// Per session: the package files its newest tree names, as handed to
    /// the lane, so a later call serves them without a read.
    held: HashMap<SessionId, BTreeMap<String, Arc<[u8]>>>,
    /// Recently read package files, shared by the sessions, newest last.
    cache: VecDeque<(String, Arc<[u8]>)>,
    /// Package files that could not be read: too large, missing, or a
    /// path the asset rule refuses. A reload brings a new intake.
    failed: HashSet<String>,
}

impl Default for ImageIntake {
    fn default() -> Self {
        Self::new(None)
    }
}

impl ImageIntake {
    /// `assets` reads the package files; without it, a tree's package
    /// images show the placeholder, as for a native gadget.
    pub(crate) fn new(assets: Option<AssetFiles>) -> Self {
        Self {
            hash: blake3_hash,
            assets,
            state: Mutex::new(IntakeState::default()),
        }
    }

    #[cfg(test)]
    fn with_hasher(mut self, hash: Hasher) -> Self {
        self.hash = hash;
        self
    }

    fn state(&self) -> std::sync::MutexGuard<'_, IntakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The images of one call of `session`: the bytes it `sent` under their
    /// keys, and the package files `tree` names when the call sent a valid
    /// tree. Also returns what that tree names, for the lane to keep.
    pub(crate) fn take(
        &self,
        session: SessionId,
        sent: Vec<(String, Arc<[u8]>)>,
        tree: Option<&ValidView<EntryIcon>>,
        warnings: &mut Vec<String>,
    ) -> (TakenImages, Option<NamedImages>) {
        let mut state = self.state();
        let mut images = Vec::new();
        for (key, bytes) in sent {
            if bytes.len() as u64 > IMAGE_BYTES {
                warnings.push(format!(
                    "Dropped the image {key:?} of a view: {} bytes, over the 8 MiB one image may have",
                    bytes.len()
                ));
                continue;
            }
            let unchanged = state
                .sent
                .get(&session)
                .and_then(|sent| sent.get(&key))
                .filter(|(incoming, _)| {
                    incoming
                        .upgrade()
                        .is_some_and(|incoming| Arc::ptr_eq(&incoming, &bytes))
                })
                .and_then(|(_, handed)| handed.upgrade());
            let shared = match unchanged {
                Some(handed) => handed,
                None => {
                    let incoming = Arc::downgrade(&bytes);
                    let shared = self.shared(&mut state, session, bytes);
                    state
                        .sent
                        .entry(session)
                        .or_default()
                        .insert(key.clone(), (incoming, Arc::downgrade(&shared)));
                    shared
                }
            };
            images.push((StoreKey::Bytes(key), shared));
        }

        let named = tree.map(named_keys);
        if let Some(named) = &named {
            self.read_assets(&mut state, session, named, warnings);
        }
        if let Some(held) = state.held.get(&session) {
            images.extend(
                held.iter()
                    .map(|(path, bytes)| (StoreKey::Asset(path.clone()), Arc::clone(bytes))),
            );
        }
        (images, named)
    }

    /// The session ended: what it held goes.
    pub(crate) fn forget(&self, session: SessionId) {
        let mut state = self.state();
        state.content.remove(&session);
        state.sent.remove(&session);
        state.held.remove(&session);
    }

    /// `bytes`, or an allocation of the session with the same content.
    fn shared(&self, state: &mut IntakeState, session: SessionId, bytes: Arc<[u8]>) -> Arc<[u8]> {
        let index = state.content.entry(session).or_default();
        let hash = (self.hash)(&bytes);
        let bucket = index.entry(hash).or_default();
        bucket.retain(|held| held.strong_count() > 0);
        // A matching hash is checked byte for byte, so even a hash that
        // collides never swaps one image for another.
        if let Some(held) = bucket
            .iter()
            .filter_map(Weak::upgrade)
            .find(|held| **held == *bytes)
        {
            return held;
        }
        bucket.push(Arc::downgrade(&bytes));
        bytes
    }

    /// Make the session hold the package files its newest tree names. A
    /// file held already, or in the cache, takes no read. Reads stop at the
    /// live budget for one call and for what the session holds, since the
    /// lane could keep no more.
    fn read_assets(
        &self,
        state: &mut IntakeState,
        session: SessionId,
        named: &HashSet<StoreKey>,
        warnings: &mut Vec<String>,
    ) {
        let paths: Vec<&str> = named
            .iter()
            .filter_map(|key| match key {
                StoreKey::Asset(path) => Some(path.as_str()),
                StoreKey::Bytes(_) => None,
            })
            .collect();
        let mut held = state.held.remove(&session).unwrap_or_default();
        held.retain(|path, _| paths.contains(&path.as_str()));
        let mut read = 0usize;
        let mut wanted: Vec<&str> = paths
            .into_iter()
            .filter(|path| !held.contains_key(*path))
            .collect();
        wanted.sort_unstable();
        for path in wanted {
            let holding: usize = held.values().map(|bytes| bytes.len()).sum();
            if state.failed.contains(path) {
                continue;
            }
            if let Some(bytes) = cached(&mut state.cache, path) {
                held.insert(path.to_owned(), bytes);
                continue;
            }
            if !room_for_one(holding) || !room_for_one(read) {
                continue;
            }
            let Some(bytes) = self.read_file(state, path, "a view", warnings) else {
                continue;
            };
            read += bytes.len();
            let bytes = self.shared(state, session, Arc::from(bytes));
            cache(&mut state.cache, path, &bytes);
            held.insert(path.to_owned(), bytes);
        }
        state.held.insert(session, held);
    }

    /// The package files the images of a search's inline view name, by
    /// path. A search has no session, so the files come from the cache the
    /// views share or a read, within the live budget for one call.
    pub(crate) fn inline_files(
        &self,
        content: &ValidNode<EntryIcon>,
        warnings: &mut Vec<String>,
    ) -> HashMap<String, Arc<[u8]>> {
        let mut named = HashSet::new();
        collect(content, &mut named);
        let mut paths: Vec<String> = named
            .into_iter()
            .filter_map(|key| match key {
                StoreKey::Asset(path) => Some(path),
                StoreKey::Bytes(_) => None,
            })
            .collect();
        paths.sort_unstable();

        let mut state = self.state();
        let mut files = HashMap::new();
        let mut read = 0usize;
        for path in paths {
            if state.failed.contains(&path) {
                continue;
            }
            if let Some(bytes) = cached(&mut state.cache, &path) {
                files.insert(path, bytes);
                continue;
            }
            if !room_for_one(read) {
                continue;
            }
            let Some(bytes) = self.read_file(&mut state, &path, "a search's inline view", warnings)
            else {
                continue;
            };
            read += bytes.len();
            let bytes: Arc<[u8]> = Arc::from(bytes);
            cache(&mut state.cache, &path, &bytes);
            files.insert(path, bytes);
        }
        files
    }

    /// Read the package file `path` for an image of `of`. A path the asset
    /// rule refuses or a file that cannot be read is written to `warnings`
    /// and never tried again; without a reader nothing is read.
    fn read_file(
        &self,
        state: &mut IntakeState,
        path: &str,
        of: &str,
        warnings: &mut Vec<String>,
    ) -> Option<Vec<u8>> {
        let assets = self.assets.as_ref()?;
        if !crate::wasm::bindings::is_package_asset_path(path) {
            warnings.push(format!(
                "The image file {path:?} of {of} is no path inside the gadget's package; it shows the placeholder"
            ));
            state.failed.insert(path.to_owned());
            return None;
        }
        match assets(path, IMAGE_BYTES) {
            Ok(bytes) => Some(bytes),
            Err(error) => {
                warnings.push(format!(
                    "The image file {path:?} of {of} could not be read ({error:#}); it shows the placeholder"
                ));
                state.failed.insert(path.to_owned());
                None
            }
        }
    }
}

/// A file is at most 8 MiB, so a read starts only while one more file of
/// that size still fits the live budget after `used` bytes.
fn room_for_one(used: usize) -> bool {
    used + IMAGE_BYTES as usize <= LIVE_IMAGE_BYTES as usize
}

/// The cached bytes of `path`, which become the newest entry.
fn cached(cache: &mut VecDeque<(String, Arc<[u8]>)>, path: &str) -> Option<Arc<[u8]>> {
    let position = cache.iter().position(|(cached, _)| cached == path)?;
    let entry = cache.remove(position).expect("the position was just found");
    let bytes = Arc::clone(&entry.1);
    cache.push_back(entry);
    Some(bytes)
}

/// Keep `bytes` of `path` as the newest cache entry, within the cache's
/// count and bytes.
fn cache(cache: &mut VecDeque<(String, Arc<[u8]>)>, path: &str, bytes: &Arc<[u8]>) {
    cache.push_back((path.to_owned(), Arc::clone(bytes)));
    let total = |cache: &VecDeque<(String, Arc<[u8]>)>| -> usize {
        cache.iter().map(|(_, bytes)| bytes.len()).sum()
    };
    while cache.len() > CACHE_FILES || (cache.len() > 1 && total(cache) > CACHE_BYTES) {
        cache.pop_front();
    }
}

/// The image sources a valid view names, as the session's store keys.
pub(crate) fn named_keys(view: &ValidView<EntryIcon>) -> HashSet<StoreKey> {
    let mut named = HashSet::new();
    let nodes = view
        .header()
        .iter()
        .chain(view.between())
        .chain(view.footer())
        .chain(view.inline().map(|inline| inline.content()));
    for node in nodes {
        collect(node, &mut named);
    }
    if let Some(collection) = view.collection() {
        for item in collection.items().iter().filter_map(|slot| slot.item()) {
            if let Some(cell) = item.cell() {
                collect(cell, &mut named);
            }
        }
    }
    if let Some(split) = view.split() {
        match split.second() {
            ValidPane::Detail(detail) => {
                if let Some(content) = detail.content() {
                    collect(content, &mut named);
                }
            }
            ValidPane::Content(node) => collect(node, &mut named),
            // A pane of a newer model crate holds no image this host draws.
            _ => {}
        }
    }
    named
}

fn collect(node: &ValidNode<EntryIcon>, named: &mut HashSet<StoreKey>) {
    match node.kind() {
        ValidKind::Image {
            source: Some(source),
            ..
        } => {
            // A source of a kind this host does not know names no bytes.
            match source {
                ImageSource::Asset(path) => {
                    named.insert(StoreKey::Asset(path.clone()));
                }
                ImageSource::Key(key) => {
                    named.insert(StoreKey::Bytes(key.clone()));
                }
                _ => {}
            }
        }
        ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
            for child in children {
                collect(child, named);
            }
        }
        ValidKind::Scroll { child, .. } => collect(child, named),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use torchsnap_gadget_ui::model;

    use torchsnap_gadget_ui::ui;

    const ONE: SessionId = SessionId(1);

    fn bytes(content: &[u8]) -> Arc<[u8]> {
        Arc::from(content)
    }

    fn view(node: ui::Node<String>) -> ValidView<EntryIcon> {
        node.validate_view_with(|message| Ok(message.clone()))
            .expect("a valid view")
            .value
            .map_icons(&mut |_| None)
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
        assert_eq!(images[0].0, StoreKey::Bytes("small".into()));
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
                [(StoreKey::Asset("img/a.png".into()), bytes(&[3u8; 100]))]
            );
            assert!(
                named
                    .expect("a tree")
                    .contains(&StoreKey::Asset("img/a.png".into()))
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
            .validate()
            .expect("valid inline content")
            .value
            .map_icons(&mut |_| None)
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
            [(StoreKey::Asset("b.png".into()), bytes(&[3u8; 10]))]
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
        let expected: HashSet<StoreKey> = [
            StoreKey::Bytes("cell".into()),
            StoreKey::Asset("detail.png".into()),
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
        assert_eq!(named, HashSet::from([StoreKey::Bytes("photo".into())]));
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
        assert_eq!(named, HashSet::from([StoreKey::Bytes("pane".into())]));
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
}
