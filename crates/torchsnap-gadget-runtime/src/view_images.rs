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
use torchsnap_gadget_ui_host::model::{ImageSource, ValidKind, ValidNode, ValidPane, ValidView};

use torchsnap_host_api::commands::types::EntryIcon;
use torchsnap_host_api::views::SessionId;

/// Reads a file of the gadget's package, refusing one longer than the cap.
pub(crate) type AssetFiles = Arc<dyn Fn(&str, u64) -> anyhow::Result<Vec<u8>> + Send + Sync>;

/// The images one call brought, each under its store key.
pub(crate) type TakenImages = Vec<(ImageSource, Arc<[u8]>)>;

/// The images a valid tree names.
pub(crate) type NamedImages = HashSet<ImageSource>;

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
            images.push((ImageSource::Key(key), shared));
        }

        let named = tree.map(named_keys);
        if let Some(named) = &named {
            self.read_assets(&mut state, session, named, warnings);
        }
        if let Some(held) = state.held.get(&session) {
            images.extend(
                held.iter()
                    .map(|(path, bytes)| (ImageSource::Asset(path.clone()), Arc::clone(bytes))),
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
        named: &HashSet<ImageSource>,
        warnings: &mut Vec<String>,
    ) {
        let paths: Vec<&str> = named
            .iter()
            .filter_map(|key| match key {
                ImageSource::Asset(path) => Some(path.as_str()),
                // Bytes sent under a key name no file of the package.
                _ => None,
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
                ImageSource::Asset(path) => Some(path),
                // Bytes sent under a key name no file of the package.
                _ => None,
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
        if !crate::bindings::is_package_asset_path(path) {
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
pub(crate) fn named_keys(view: &ValidView<EntryIcon>) -> HashSet<ImageSource> {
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

fn collect(node: &ValidNode<EntryIcon>, named: &mut HashSet<ImageSource>) {
    match node.kind() {
        ValidKind::Image {
            source: Some(source),
            ..
        } => {
            // A source of a kind this host does not know names no bytes.
            match source {
                ImageSource::Asset(path) => {
                    named.insert(ImageSource::Asset(path.clone()));
                }
                ImageSource::Key(key) => {
                    named.insert(ImageSource::Key(key.clone()));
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
#[path = "view_images_tests.rs"]
mod tests;
