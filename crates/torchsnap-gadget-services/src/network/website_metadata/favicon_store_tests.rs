// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use tempfile::TempDir;

#[test]
fn a_favicons_decode_takes_the_share_of_its_websites_host() {
    assert_eq!(
        favicon_source("https://example.com/favicon.ico"),
        DecodeSource::Website("example.com".to_owned())
    );
    assert_eq!(
        favicon_source("not a url"),
        DecodeSource::Website("not a url".to_owned())
    );
}

fn website(host: &str) -> Option<DecodeSource> {
    Some(DecodeSource::Website(host.to_owned()))
}

#[test]
fn a_stored_favicon_names_its_website_by_its_key() {
    let tmp = TempDir::new().expect("create temp dir");
    let store = store(&tmp);
    for url in [
        "https://cdn.example.com/a.svg",
        "https://cdn.example.com/b.svg",
    ] {
        let stored = store
            .store(url, SVG_BYTES, "image/svg+xml")
            .stored()
            .expect("an SVG is stored");
        assert_eq!(
            store.website_of(&stored.key),
            website("cdn.example.com"),
            "{url}"
        );
    }
    let unknown = StorageKey::new("https://other.example/i.svg").to_string();
    assert_eq!(store.website_of(&unknown), None);
}

#[test]
fn a_learned_website_is_forgotten_with_its_favicon_file() {
    let tmp = TempDir::new().expect("create temp dir");
    let store = store(&tmp);
    let (kept, dropped) = ("a".repeat(64), "b".repeat(64));
    store.learn_website(&kept, "https://kept.example/i.png");
    store.learn_website(&dropped, "https://dropped.example/i.png");

    store.cleanup(std::slice::from_ref(&kept));
    assert_eq!(store.website_of(&kept), website("kept.example"));
    assert_eq!(store.website_of(&dropped), None);

    store.clear();
    assert_eq!(store.website_of(&kept), None);
}

#[test]
fn past_the_cap_no_further_website_is_learned() {
    let tmp = TempDir::new().expect("create temp dir");
    let store = store(&tmp);
    for index in 0..MAX_KNOWN_WEBSITES {
        store.learn_website(&format!("{index:064x}"), "https://a.example/i.png");
    }

    store.learn_website("late", "https://b.example/i.png");
    assert_eq!(store.website_of("late"), None);
    // A favicon the store knows may still change its website.
    let first = format!("{:064x}", 0);
    store.learn_website(&first, "https://c.example/i.png");
    assert_eq!(store.website_of(&first), website("c.example"));
}

/// Build a tiny solid-colour PNG at runtime via the `image` crate.
/// We don't use a hand-rolled byte literal because the WebP encoder
/// path requires a `DynamicImage` that survives `resize` and
/// `write_to(WebP)` — easiest to start from a real image rather
/// than a hand-crafted minimal stream.
fn make_png_bytes() -> Vec<u8> {
    use image::{ImageBuffer, ImageFormat, Rgba};
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(16, 16, Rgba([255, 0, 0, 255]));
    let mut bytes: Vec<u8> = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png)
        .expect("encode test PNG");
    bytes
}

const SVG_BYTES: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'/>";

fn store(tmp: &TempDir) -> FaviconStore {
    FaviconStore::new(tmp.path().to_path_buf())
}

/// The formats a favicon comes in.
#[test]
fn a_favicon_is_converted_to_webp() {
    use image::ImageFormat;
    for (format, mime) in [
        (ImageFormat::Png, "image/png"),
        (ImageFormat::Ico, "image/x-icon"),
        (ImageFormat::Jpeg, "image/jpeg"),
        (ImageFormat::Gif, "image/gif"),
        (ImageFormat::WebP, "image/webp"),
    ] {
        let tmp = TempDir::new().expect("temp dir");
        // RGB for JPEG, which has no transparency.
        let picture = image::DynamicImage::new_rgb8(16, 16);
        let picture = match format {
            ImageFormat::Ico => image::DynamicImage::ImageRgba8(picture.into_rgba8()),
            _ => picture,
        };
        let mut bytes = Vec::new();
        picture
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("encodes");

        let stored = store(&tmp)
            .store("https://example.test/icon", &bytes, mime)
            .stored()
            .unwrap_or_else(|| panic!("{mime} stored"));

        assert_eq!(stored.ext, "webp", "{mime}");
        assert!(std::path::Path::new(&stored.path).exists(), "{mime}");
    }
}

#[test]
fn store_keeps_svg_as_is_when_decode_fails() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    let stored = s
        .store("https://example.test/icon.svg", SVG_BYTES, "image/svg+xml")
        .stored()
        .expect("svg stored");
    assert_eq!(stored.ext, "svg");
    assert!(std::path::Path::new(&stored.path).exists());
}

/// The host's decoders for gadgets' pictures are no favicon decoders.
#[test]
fn a_tiff_or_bmp_favicon_is_stored_as_it_is() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    for format in [image::ImageFormat::Tiff, image::ImageFormat::Bmp] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 2)
            .write_to(&mut bytes, format)
            .expect("encodes");
        let url = format!("https://example.test/{format:?}");

        let stored = s
            .store(&url, &bytes.into_inner(), "application/octet-stream")
            .stored()
            .expect("stored");

        assert_eq!(stored.ext, "bin", "{format:?}");
    }
}

#[test]
fn store_uses_extension_from_unknown_content_type() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    // Bytes that the image crate cannot decode and that aren't SVG.
    let blob = b"not an image at all";
    let stored = s
        .store("https://example.test/x", blob, "application/octet-stream")
        .stored()
        .expect("raw stored");
    assert_eq!(stored.ext, "bin");
}

#[test]
fn store_is_idempotent_for_same_url() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    let first = s
        .store("https://example.test/i.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("first store");
    let second = s
        .store("https://example.test/i.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("second store");
    assert_eq!(first.key, second.key);
    assert_eq!(first.path, second.path);
}

#[test]
fn resolve_returns_path_for_stored_favicon() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    let stored = s
        .store("https://example.test/i.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("stored");
    let resolved = s.resolve(&stored.key, &stored.ext).expect("resolved");
    assert_eq!(resolved, stored.path);
}

#[test]
fn resolve_returns_none_for_missing_favicon() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    // Valid 64-char hex but never stored.
    let key = "0".repeat(64);
    assert!(s.resolve(&key, "webp").is_none());
}

// `resolve` takes its key and extension from icon URLs a gadget wrote,
// so every text a gadget can send must end in `None`, not in a panic
// or a path outside the cache.

#[test]
fn resolve_refuses_keys_that_are_too_short_to_shard() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    for key in ["", "a", "\u{e9}", "a\u{e9}"] {
        assert_eq!(s.resolve(key, "png"), None, "{key:?}");
    }
}

#[test]
fn resolve_does_not_leave_the_cache_directory() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = tmp.path().join("a/b/favicons");
    // `..` walks up only through folders that exist.
    std::fs::create_dir_all(&cache).expect("mkdir the cache");
    let s = FaviconStore::new(cache);
    let outside = tmp.path().join("real.png");
    std::fs::write(&outside, "image").expect("plant a file outside the cache");
    let absolute = tmp.path().join("real");
    let absolute = absolute.to_str().expect("utf-8 path");

    // Joined to the cache, the relative key reaches `real.png`.
    assert_eq!(s.resolve("../../real", "png"), None);
    // An absolute key replaces the base directory on `join`.
    assert_eq!(s.resolve(absolute, "png"), None);
}

#[test]
fn resolve_refuses_a_key_that_is_no_lowercase_hash() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    let key = StorageKey::new("https://example.test/icon.png");
    let hex: &str = &key;
    let upper = hex.to_uppercase();
    let shard = tmp.path().join(&upper[..2]);
    std::fs::create_dir_all(&shard).expect("mkdir");
    std::fs::write(shard.join(format!("{upper}.png")), "image").expect("plant");

    assert_eq!(s.resolve(&upper, "png"), None);
    assert_eq!(s.resolve(&hex[..63], "png"), None);
}

#[test]
fn resolve_refuses_an_extension_the_store_never_writes() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    let key = StorageKey::new("https://example.test/icon.png");
    let hex: &str = &key;
    let shard = tmp.path().join(&hex[..2]);
    std::fs::create_dir_all(&shard).expect("mkdir");
    for extension in ["exe", "png.exe", "", "WEBP"] {
        std::fs::write(shard.join(format!("{hex}.{extension}")), "x").expect("plant");
        assert_eq!(s.resolve(hex, extension), None, "{extension:?}");
    }
}

#[test]
fn every_extension_the_store_writes_is_one_resolve_accepts() {
    let written = [
        WEBP_EXT.to_string(),
        ext_from_content_type("image/svg+xml"),
        ext_from_content_type("image/png"),
        ext_from_content_type("image/x-icon"),
        ext_from_content_type("image/vnd.microsoft.icon"),
        ext_from_content_type("image/jpeg"),
        ext_from_content_type("image/gif"),
        ext_from_content_type("image/webp"),
        ext_from_content_type("text/html"),
    ];
    for extension in written {
        assert!(
            HOST_FAVICON_EXTENSIONS.contains(&extension.as_str()),
            "{extension}"
        );
    }
}

#[test]
fn cleanup_removes_files_not_in_valid_set() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    let keep = s
        .store(
            "https://example.test/keep.png",
            &make_png_bytes(),
            "image/png",
        )
        .stored()
        .expect("keep stored");
    let drop = s
        .store("https://example.test/drop.svg", SVG_BYTES, "image/svg+xml")
        .stored()
        .expect("drop stored");

    s.cleanup(std::slice::from_ref(&keep.key));

    assert!(s.resolve(&keep.key, &keep.ext).is_some());
    assert!(s.resolve(&drop.key, &drop.ext).is_none());
}

#[test]
fn disk_usage_reflects_total_bytes() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    assert_eq!(s.disk_usage(), 0);
    s.store("https://example.test/a.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("stored");
    s.store("https://example.test/b.svg", SVG_BYTES, "image/svg+xml")
        .stored()
        .expect("stored");
    assert!(s.disk_usage() > 0);
}

#[test]
fn clear_empties_directory() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store(&tmp);
    let stored = s
        .store("https://example.test/a.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("stored");
    assert!(s.resolve(&stored.key, &stored.ext).is_some());

    s.clear();
    assert!(s.resolve(&stored.key, &stored.ext).is_none());
    assert_eq!(s.disk_usage(), 0);
}

// =========================================================
// ext_from_content_type — pure mapping, exhaustively covered.
// =========================================================

#[test]
fn ext_from_content_type_known_types() {
    assert_eq!(ext_from_content_type("image/svg+xml"), "svg");
    assert_eq!(ext_from_content_type("image/png"), "png");
    assert_eq!(ext_from_content_type("image/x-icon"), "ico");
    assert_eq!(ext_from_content_type("image/vnd.microsoft.icon"), "ico");
    assert_eq!(ext_from_content_type("image/jpeg"), "jpg");
    assert_eq!(ext_from_content_type("image/gif"), "gif");
    assert_eq!(ext_from_content_type("image/webp"), "webp");
}

#[test]
fn ext_from_content_type_unknown_falls_back_to_bin() {
    assert_eq!(ext_from_content_type("image/heic"), "bin");
    assert_eq!(ext_from_content_type("application/json"), "bin");
    assert_eq!(ext_from_content_type(""), "bin");
}

/// A store holding one favicon in a directory that cannot be
/// changed, so removing the file fails.
#[cfg(unix)]
fn store_with_undeletable_favicon(
    tmp: &TempDir,
) -> (FaviconStore, torchsnap_test_support::ReadOnlyDir) {
    let s = store(tmp);
    let stored = s
        .store("https://example.test/icon.svg", SVG_BYTES, "image/svg+xml")
        .stored()
        .expect("svg stored");
    let shard = std::path::Path::new(&stored.path)
        .parent()
        .expect("shard directory")
        .to_owned();
    (s, torchsnap_test_support::ReadOnlyDir::new(shard))
}

#[cfg(unix)]
#[test]
fn a_cleanup_that_cannot_delete_a_file_logs_the_cause_at_debug() {
    let tmp = TempDir::new().expect("temp dir");
    let (s, _locked) = store_with_undeletable_favicon(&tmp);

    let records = torchsnap_test_support::log_capture::capture(|| s.cleanup(&[]));

    let debug: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Debug)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(debug.len(), 1, "{records:?}");
    assert!(
        debug[0].starts_with("website metadata: remove an orphaned favicon: delete "),
        "{}",
        debug[0]
    );
}

#[cfg(unix)]
#[test]
fn clearing_the_favicons_logs_a_file_that_cannot_be_deleted_at_debug() {
    let tmp = TempDir::new().expect("temp dir");
    let (s, _locked) = store_with_undeletable_favicon(&tmp);

    let records = torchsnap_test_support::log_capture::capture(|| s.clear());

    let debug: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Debug)
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(debug.len(), 1, "{records:?}");
    assert!(
        debug[0].starts_with("website metadata: remove a cached favicon: delete "),
        "{}",
        debug[0]
    );
}

// ---------------------------------------------------------
// The image pool
// ---------------------------------------------------------

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};

use crate::images::image_pool::MAX_PENDING;

/// The longest a held pool job waits when nobody opens its gate.
const GATE_TIMEOUT: Duration = Duration::from_secs(30);

/// A pool of the test's own that counts a job as hanging as soon as it
/// runs.
fn private_pool() -> &'static ImagePool {
    Box::leak(Box::new(ImagePool::new(2).with_start_grace(Duration::ZERO)))
}

/// A store that decodes on `pool` with `decoder`, waits up to thirty
/// seconds for a decode and keeps a stall for `stall_window`.
fn store_on(
    tmp: &TempDir,
    pool: &'static ImagePool,
    stall_window: Duration,
    decoder: Decoder,
) -> FaviconStore {
    FaviconStore::with_decode_pool(
        tmp.path().to_path_buf(),
        pool,
        Duration::from_secs(30),
        stall_window,
    )
    .with_decoder(decoder)
}

fn real_decoder() -> Decoder {
    Arc::new(decode_to_webp)
}

/// A decoder that counts its calls and answers `None`.
fn counting_decoder(calls: &Arc<AtomicUsize>) -> Decoder {
    let calls = Arc::clone(calls);
    Arc::new(move |_, _| {
        calls.fetch_add(1, Ordering::SeqCst);
        None
    })
}

/// A job that holds a pool thread until its gate is dropped.
fn held(gate: Receiver<()>) -> impl FnOnce() + Send + 'static {
    move || {
        torchsnap_base::best_effort::discard(
            gate.recv_timeout(GATE_TIMEOUT),
            "an opened or dropped gate",
        );
    }
}

#[test]
fn an_svg_is_stored_even_while_the_pool_is_stalled() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store_on(
        &tmp,
        private_pool(),
        Duration::from_secs(3600),
        real_decoder(),
    );
    s.stall();

    let outcome = s.store("https://example.test/icon.svg", SVG_BYTES, "image/svg+xml");

    let stored = outcome.stored().expect("the svg is stored");
    assert_eq!(stored.ext, "svg");
}

#[test]
fn bytes_of_no_raster_format_never_reach_the_pool() {
    let tmp = TempDir::new().expect("temp dir");
    let calls = Arc::new(AtomicUsize::new(0));
    let s = store_on(
        &tmp,
        private_pool(),
        Duration::ZERO,
        counting_decoder(&calls),
    );

    s.store("https://example.test/icon.svg", SVG_BYTES, "image/svg+xml");

    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_favicon_beyond_the_size_limit_is_kept_raw_and_not_decoded() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store_on(&tmp, private_pool(), Duration::ZERO, real_decoder());
    let image = image::RgbaImage::from_pixel(2000, 1, image::Rgba([1, 2, 3, 255]));
    let mut wide = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut wide), image::ImageFormat::Png)
        .expect("encode a wide png");

    let stored = s
        .store("https://example.test/wide.png", &wide, "image/png")
        .stored()
        .expect("the bytes are stored raw");

    assert_eq!(stored.ext, "png", "a decode would have made it webp");
}

#[test]
fn a_stalled_store_answers_a_second_url_without_the_pool() {
    let tmp = TempDir::new().expect("temp dir");
    let calls = Arc::new(AtomicUsize::new(0));
    let s = store_on(
        &tmp,
        private_pool(),
        Duration::from_secs(3600),
        counting_decoder(&calls),
    );
    s.stall();

    let outcome = s.store("https://example.test/b.png", &make_png_bytes(), "image/png");

    assert!(matches!(outcome, StoreOutcome::Unavailable));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_refused_job_is_unavailable_and_stalls_the_store() {
    let tmp = TempDir::new().expect("temp dir");
    let pool = private_pool();
    let mut gates = Vec::new();
    let mut jobs = Vec::new();
    for _ in 0..MAX_PENDING {
        let (gate, at) = channel();
        gates.push(gate);
        jobs.push(pool.spawn(held(at)).expect("the pool has room"));
    }
    let s = store_on(&tmp, pool, Duration::from_secs(3600), real_decoder());

    let outcome = s.store("https://example.test/a.png", &make_png_bytes(), "image/png");

    assert!(matches!(outcome, StoreOutcome::Unavailable));
    assert!(s.is_stalled());
    drop(gates);
    drop(jobs);
}

#[test]
fn a_decoder_that_panics_leaves_the_bytes_stored_raw() {
    let tmp = TempDir::new().expect("temp dir");
    let s = store_on(
        &tmp,
        private_pool(),
        Duration::ZERO,
        Arc::new(|_, _| panic!("the decoder fails on these bytes")),
    );

    let stored = s
        .store("https://example.test/a.png", &make_png_bytes(), "image/png")
        .stored()
        .expect("the bytes are stored raw");

    assert_eq!(stored.ext, "png");
    assert!(std::path::Path::new(&stored.path).exists());
    assert!(!s.is_stalled(), "bytes that fail do not stall the pool");
}

#[test]
fn a_decode_that_hangs_is_not_attempted_again() {
    let tmp = TempDir::new().expect("temp dir");
    let calls = Arc::new(AtomicUsize::new(0));
    let (gate, at) = channel::<()>();
    let at = std::sync::Mutex::new(at);
    let (entered, entered_at) = channel::<()>();
    let entered = std::sync::Mutex::new(entered);
    let entered_at = std::sync::Mutex::new(entered_at);
    let counted = Arc::clone(&calls);
    let s = store_on(
        &tmp,
        private_pool(),
        Duration::ZERO,
        Arc::new(move |_, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            torchsnap_base::best_effort::discard(
                entered.lock().expect("no panic holds it").send(()),
                "the test may be over",
            );
            torchsnap_base::best_effort::discard(
                at.lock()
                    .expect("no panic holds it")
                    .recv_timeout(GATE_TIMEOUT),
                "an opened or dropped gate",
            );
            None
        }),
    )
    // The wait ends when the decoder has started, not by a clock.
    .with_waiter(Arc::new(move |_, _| {
        entered_at
            .lock()
            .expect("no panic holds it")
            .recv_timeout(GATE_TIMEOUT)
            .expect("the decoder starts");
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    }));
    let url = "https://example.test/hang.png";

    let first = s.store(url, &make_png_bytes(), "image/png");
    let second = s.store(url, &make_png_bytes(), "image/png");

    assert!(matches!(first, StoreOutcome::Hung), "the bytes hang");
    assert!(matches!(second, StoreOutcome::Hung));
    assert_eq!(calls.load(Ordering::SeqCst), 1, "submitted once");
    drop(gate);
}

#[test]
fn a_decode_that_never_left_the_queue_is_attempted_again_later() {
    let tmp = TempDir::new().expect("temp dir");
    let pool = private_pool();
    let (first, first_at) = channel();
    let (second, second_at) = channel();
    let jobs = [
        pool.spawn(held(first_at)).expect("room"),
        pool.spawn(held(second_at)).expect("room"),
    ];
    let calls = Arc::new(AtomicUsize::new(0));
    let waits = Arc::new(AtomicUsize::new(0));
    let counted_waits = Arc::clone(&waits);
    let s = store_on(&tmp, pool, Duration::ZERO, counting_decoder(&calls)).with_waiter(Arc::new(
        move |receiver, _| {
            // The first wait gives up at once, while the job is queued
            // behind the two held ones; later waits are real.
            if counted_waits.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            } else {
                receiver.recv_timeout(GATE_TIMEOUT)
            }
        },
    ));

    let queued = s.store("https://example.test/q.png", &make_png_bytes(), "image/png");
    drop((first, second));
    drop(jobs);
    let retried = s.store("https://example.test/q.png", &make_png_bytes(), "image/png");

    assert!(matches!(queued, StoreOutcome::Unavailable));
    assert!(
        matches!(retried, StoreOutcome::Stored(_)),
        "the retry reached the decoder"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
