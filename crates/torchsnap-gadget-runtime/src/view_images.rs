// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The images of a view call
//
// A view's call brings image bytes beside its tree, and its tree names
// files of the gadget's package and blobs of its database. Before the
// lane takes the answer, the target checks the bytes, shares equal bytes,
// reads the package files the tree names and opens the blobs, without
// reading their content. This runs on the drain outside the lane's lock;
// the lane then only admits the results against its budget.
// =========================================================

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use torchsnap_base::blob::{Blob, ReadBounds};
use torchsnap_gadget_ui::limits::{MAX_IMAGE_BYTES, MAX_LIVE_IMAGE_BYTES, MAX_STORED_IMAGE_BYTES};
use torchsnap_storage::ReadError;
use torchsnap_ui_kit::primitives::ImageSource;

use torchsnap_gadget_services::host_api::views::{Picture, SessionId};

use crate::runtime::WasmGadgetInstance;

/// Reads a file of the gadget's package, refusing one longer than the cap.
pub(crate) type AssetFiles = Arc<dyn Fn(&str, u64) -> anyhow::Result<Vec<u8>> + Send + Sync>;

/// Opens the blob under a key of the gadget's database within the bounds,
/// `None` when there is none.
pub(crate) type OpenBlob =
    Arc<dyn Fn(&str, &ReadBounds) -> Result<Option<Arc<dyn Blob>>, ReadError> + Send + Sync>;

/// How long the open of a blob may wait for the database. A search's answer
/// can arrive while another call of the gadget holds it.
const OPEN_TIMEOUT: Duration = Duration::from_secs(1);

/// The blobs of the database of `instance`. It opens none once the instance
/// is gone.
pub(crate) fn database_blobs(instance: &Arc<WasmGadgetInstance>) -> OpenBlob {
    let instance = Arc::downgrade(instance);
    Arc::new(
        move |key, bounds| match instance.upgrade().and_then(|instance| instance.database()) {
            Some(database) => database.open_blob(key, bounds),
            None => Ok(None),
        },
    )
}

/// The images one call brought, each under its store key.
pub(crate) type TakenImages = Vec<(ImageSource, Picture)>;

/// One session's bytes by content hash.
type ContentIndex = HashMap<[u8; 32], Vec<Weak<[u8]>>>;

/// The most package files the cache keeps, and their bytes together.
const MAX_CACHE_FILES: usize = 16;
const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;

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
    blobs: Option<OpenBlob>,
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
    /// Per session: the keys whose picture a call replaced and that were
    /// reported already.
    conflicts: HashMap<SessionId, HashSet<String>>,
    /// Per session: the package files its newest tree names, as handed to
    /// the lane, so a later call serves them without a read.
    held: HashMap<SessionId, BTreeMap<String, Arc<[u8]>>>,
    /// Recently read package files, shared by the sessions, newest last.
    cache: VecDeque<(String, Arc<[u8]>)>,
    /// Package files that could not be read: too large, missing, or a
    /// path the asset rule refuses. A reload brings a new intake.
    failed: HashSet<String>,
    /// The opened blobs, by key, so that an unchanged key keeps its handle
    /// and the launcher its decoded picture. Weak, as the sessions and the
    /// launcher decide what stays.
    stored: HashMap<String, Weak<dyn Blob>>,
    /// Per session: the blobs its newest tree names.
    held_blobs: HashMap<SessionId, BTreeMap<String, Arc<dyn Blob>>>,
    /// The blob keys that showed the placeholder and were reported.
    refused_blobs: HashSet<String>,
}

impl Default for ImageIntake {
    fn default() -> Self {
        Self::new(None, None)
    }
}

impl ImageIntake {
    /// `assets` reads the package files and `blobs` opens the stored
    /// blobs; without one, a tree's pictures of that kind show the
    /// placeholder, as for a native gadget.
    pub(crate) fn new(assets: Option<AssetFiles>, blobs: Option<OpenBlob>) -> Self {
        Self {
            hash: blake3_hash,
            assets,
            blobs,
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
    /// keys, and the package files and stored blobs among `named`, the
    /// images of the tree when the call sent a checked one.
    pub(crate) fn take(
        &self,
        session: SessionId,
        sent: Vec<(String, Arc<[u8]>)>,
        named: Option<&HashSet<ImageSource>>,
        warnings: &mut Vec<String>,
    ) -> TakenImages {
        // Opened first, as an open can wait for the database.
        let opened = named.map(|named| self.open_blobs(named, warnings));
        let mut state = self.state();
        let mut images = Vec::new();
        for (key, bytes) in sent {
            if bytes.len() as u64 > MAX_IMAGE_BYTES {
                warnings.push(format!(
                    "Dropped the image {key:?} of a view: {} bytes, over the 8 MiB one image may have",
                    bytes.len()
                ));
                continue;
            }
            let held = state
                .sent
                .get(&session)
                .and_then(|sent| sent.get(&key))
                .and_then(|(incoming, handed)| {
                    let resent = incoming
                        .upgrade()
                        .is_some_and(|incoming| Arc::ptr_eq(&incoming, &bytes));
                    Some((resent, handed.upgrade()?))
                });
            if let Some((resent, handed)) = &held {
                if *resent {
                    images.push((ImageSource::Key(key), Picture::Held(Arc::clone(handed))));
                    continue;
                }
                // Other bytes under a key replace its picture. The console
                // hears of the key once, as a gadget that resends its
                // trees would repeat it with every call. The slice
                // comparison checks the length before the bytes.
                if **handed != *bytes
                    && state
                        .conflicts
                        .entry(session)
                        .or_default()
                        .insert(key.clone())
                {
                    warnings.push(format!(
                        "The image {key:?} of a view came with other bytes than the picture it held under that key: the new picture replaces the old one. Use a new key for each picture instead, as a key whose picture changes is decoded again"
                    ));
                }
            }
            let incoming = Arc::downgrade(&bytes);
            let shared = self.shared(&mut state, session, bytes);
            state
                .sent
                .entry(session)
                .or_default()
                .insert(key.clone(), (incoming, Arc::downgrade(&shared)));
            images.push((ImageSource::Key(key), Picture::Held(shared)));
        }

        if let Some(named) = named {
            self.read_assets(&mut state, session, named, warnings);
        }
        if let Some(held) = state.held.get(&session) {
            images.extend(held.iter().map(|(path, bytes)| {
                (
                    ImageSource::Asset(path.clone()),
                    Picture::Held(Arc::clone(bytes)),
                )
            }));
        }
        if let Some(opened) = opened {
            state.held_blobs.insert(session, opened);
        }
        if let Some(held) = state.held_blobs.get(&session) {
            images.extend(held.iter().map(|(key, blob)| {
                (
                    ImageSource::Blob(key.clone()),
                    Picture::Stored(Arc::clone(blob)),
                )
            }));
        }
        images
    }

    /// The session ended: what it held goes.
    pub(crate) fn forget(&self, session: SessionId) {
        let mut state = self.state();
        state.content.remove(&session);
        state.sent.remove(&session);
        state.conflicts.remove(&session);
        state.held.remove(&session);
        state.held_blobs.remove(&session);
    }

    /// The blobs `named` names, by key. One held already is not opened
    /// again. The lock is not held while the database is asked, so that
    /// other sessions and a search's answer are not held up.
    fn open_blobs(
        &self,
        named: &HashSet<ImageSource>,
        warnings: &mut Vec<String>,
    ) -> BTreeMap<String, Arc<dyn Blob>> {
        let mut blobs = BTreeMap::new();
        let Some(open) = &self.blobs else {
            return blobs;
        };
        let mut keys: Vec<&str> = named
            .iter()
            .filter_map(|source| match source {
                ImageSource::Blob(key) => Some(key.as_str()),
                ImageSource::Asset(_) | ImageSource::Key(_) => None,
            })
            .collect();
        keys.sort_unstable();
        // One wait for all keys of a call, so a database that is busy does
        // not cost a second per picture.
        let bounds = ReadBounds {
            deadline: Instant::now() + OPEN_TIMEOUT,
            abort: None,
        };
        for key in keys {
            let held = self.state().stored.get(key).and_then(Weak::upgrade);
            if let Some(blob) = held {
                blobs.insert(key.to_owned(), blob);
                continue;
            }
            let refusal = match open(key, &bounds) {
                Ok(Some(blob)) if blob.size_bytes() <= MAX_STORED_IMAGE_BYTES => {
                    let mut state = self.state();
                    // Another thread may have opened it meanwhile; its
                    // handle is the one the launcher knows.
                    let blob = state
                        .stored
                        .get(key)
                        .and_then(Weak::upgrade)
                        .unwrap_or(blob);
                    state.stored.retain(|_, held| held.strong_count() > 0);
                    state.stored.insert(key.to_owned(), Arc::downgrade(&blob));
                    state.refused_blobs.remove(key);
                    blobs.insert(key.to_owned(), blob);
                    continue;
                }
                Ok(Some(blob)) => format!(
                    "has {} bytes, over the 64 MiB a picture may have",
                    blob.size_bytes()
                ),
                Ok(None) => "is not stored".to_owned(),
                // Out of time: the next tree or answer tries again.
                Err(ReadError::Stopped) => continue,
                Err(ReadError::Gone) => "cannot be read, as the database is closed".to_owned(),
                Err(ReadError::Failed(error)) => format!("cannot be read ({error:#})"),
            };
            if remember(&mut self.state().refused_blobs, key) {
                warnings.push(format!(
                    "A picture shows the placeholder: its blob {key:?} {refusal}"
                ));
            }
        }
        blobs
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
                // Bytes under a key and blobs are no files of the package.
                ImageSource::Key(_) | ImageSource::Blob(_) => None,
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

    /// The pictures `images`, the images of a search's inline view, name:
    /// package files and stored blobs. A search has no session, so the
    /// files come from the cache the views share or a read, within the live
    /// budget for one call.
    pub(crate) fn inline_pictures(
        &self,
        images: &[&ImageSource],
        warnings: &mut Vec<String>,
    ) -> HashMap<ImageSource, Picture> {
        let named: HashSet<ImageSource> = images.iter().map(|source| (*source).clone()).collect();
        let mut pictures: HashMap<ImageSource, Picture> = self
            .open_blobs(&named, warnings)
            .into_iter()
            .map(|(key, blob)| (ImageSource::Blob(key), Picture::Stored(blob)))
            .collect();
        let mut paths: Vec<String> = images
            .iter()
            .filter_map(|source| match source {
                ImageSource::Asset(path) => Some(path.clone()),
                // Bytes under a key and blobs are no files of the package.
                ImageSource::Key(_) | ImageSource::Blob(_) => None,
            })
            .collect();
        paths.sort_unstable();
        paths.dedup();

        let mut state = self.state();
        let mut read = 0usize;
        for path in paths {
            if state.failed.contains(&path) {
                continue;
            }
            if let Some(bytes) = cached(&mut state.cache, &path) {
                pictures.insert(ImageSource::Asset(path), Picture::Held(bytes));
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
            pictures.insert(ImageSource::Asset(path), Picture::Held(bytes));
        }
        pictures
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
        if torchsnap_gadget_services::host_api::entry_icon::GadgetAssetPath::parse(path).is_err() {
            warnings.push(format!(
                "The image file {path:?} of {of} is no path inside the gadget's package; it shows the placeholder"
            ));
            remember(&mut state.failed, path);
            return None;
        }
        match assets(path, MAX_IMAGE_BYTES) {
            Ok(bytes) => Some(bytes),
            Err(error) => {
                warnings.push(format!(
                    "The image file {path:?} of {of} could not be read ({error:#}); it shows the placeholder"
                ));
                remember(&mut state.failed, path);
                None
            }
        }
    }
}

/// How many keys or paths the intake remembers as reported. A gadget that
/// names more than these is warned again and has its files tried again.
const MAX_REMEMBERED: usize = 1024;

/// Adds `name` to `set`, which starts over when a new name finds it full.
/// Whether `name` was not in it.
fn remember(set: &mut HashSet<String>, name: &str) -> bool {
    if set.len() >= MAX_REMEMBERED && !set.contains(name) {
        set.clear();
    }
    set.insert(name.to_owned())
}

/// A file is at most 8 MiB, so a read starts only while one more file of
/// that size still fits the live budget after `used` bytes.
fn room_for_one(used: usize) -> bool {
    used + MAX_IMAGE_BYTES as usize <= MAX_LIVE_IMAGE_BYTES as usize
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
    while cache.len() > MAX_CACHE_FILES || (cache.len() > 1 && total(cache) > MAX_CACHE_BYTES) {
        cache.pop_front();
    }
}

/// A blob of `size` bytes that holds none of them and refuses to be read,
/// for tests of what happens to a picture before it is drawn.
#[cfg(test)]
pub(crate) struct SizedBlob(pub(crate) u64);

#[cfg(test)]
impl Blob for SizedBlob {
    fn size_bytes(&self) -> u64 {
        self.0
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(
        &self,
        _offset: u64,
        _max_bytes: usize,
        _bounds: &ReadBounds,
    ) -> Result<Vec<u8>, torchsnap_base::blob::BlobError> {
        panic!("the content of this blob is not read")
    }
}

#[cfg(test)]
#[path = "view_images_tests.rs"]
mod tests;
