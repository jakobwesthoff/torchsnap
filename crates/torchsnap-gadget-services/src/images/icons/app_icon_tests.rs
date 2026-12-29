// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use tempfile::TempDir;
use torchsnap_gadget_manifest::test_support::gid;

fn test_image() -> DynamicImage {
    let img: image::ImageBuffer<image::Rgba<u8>, Vec<u8>> =
        image::ImageBuffer::from_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
    DynamicImage::ImageRgba8(img)
}

#[test]
fn resolve_with_returns_none_when_lookup_fails() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let extract_calls = Cell::new(0);

    let result = resolve_with(
        &cache,
        &gid("test-gadget"),
        "com.example.missing",
        None,
        |_| None,
        |_| {
            extract_calls.set(extract_calls.get() + 1);
            Ok(Some(test_image()))
        },
    );

    assert!(result.is_none());
    assert_eq!(
        extract_calls.get(),
        0,
        "extract must not run when lookup fails"
    );
}

#[test]
fn resolve_with_returns_none_when_extract_errors() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());

    let result = resolve_with(
        &cache,
        &gid("test-gadget"),
        "com.example.app",
        None,
        |_| Some("/Applications/Example.app".to_string()),
        |_| Err(anyhow::anyhow!("extraction failed")),
    );

    assert!(result.is_none());
}

#[test]
fn resolve_with_returns_none_when_extract_finds_no_icon() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());

    let result = resolve_with(
        &cache,
        &gid("test-gadget"),
        "com.example.app",
        None,
        |_| Some("/Applications/Example.app".to_string()),
        |_| Ok(None),
    );

    assert!(result.is_none());
}

#[test]
fn resolve_with_caches_on_cold_miss() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let extract_calls = Cell::new(0);

    let result = resolve_with(
        &cache,
        &gid("test-gadget"),
        "com.example.app",
        None,
        |_| Some("/Applications/Example.app".to_string()),
        |_| {
            extract_calls.set(extract_calls.get() + 1);
            Ok(Some(test_image()))
        },
    );

    let path = result.expect("should resolve to a cached path");
    assert!(
        path.path().extension() == Some("webp".as_ref()),
        "cached file should be WebP"
    );
    assert!(path.path().is_absolute(), "cached path should be absolute");
    assert!(path.path().exists(), "cached file should exist on disk");
    assert_eq!(extract_calls.get(), 1);
}

#[test]
fn resolve_with_reuses_cache_on_warm_hit() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());
    let extract_calls = Cell::new(0);

    let first = resolve_with(
        &cache,
        &gid("test-gadget"),
        "com.example.app",
        None,
        |_| Some("/Applications/Example.app".to_string()),
        |_| {
            extract_calls.set(extract_calls.get() + 1);
            Ok(Some(test_image()))
        },
    )
    .expect("first resolve should populate the cache");

    let second = resolve_with(
        &cache,
        &gid("test-gadget"),
        "com.example.app",
        None,
        |_| Some("/Applications/Example.app".to_string()),
        |_| {
            extract_calls.set(extract_calls.get() + 1);
            Ok(Some(test_image()))
        },
    )
    .expect("second resolve should hit the cache");

    assert_eq!(first, second, "warm hit should return the same path");
    assert_eq!(
        extract_calls.get(),
        1,
        "extract must not run again on a warm hit"
    );
}

#[test]
fn resolve_with_different_identifiers_produce_different_files() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = IconCache::new(tmp.path().to_path_buf());

    let path_a = resolve_with(
        &cache,
        &gid("test-gadget"),
        "com.example.a",
        None,
        |_| Some("/Applications/A.app".to_string()),
        |_| Ok(Some(test_image())),
    )
    .expect("resolve a");

    let path_b = resolve_with(
        &cache,
        &gid("test-gadget"),
        "com.example.b",
        None,
        |_| Some("/Applications/B.app".to_string()),
        |_| Ok(Some(test_image())),
    )
    .expect("resolve b");

    assert_ne!(
        path_a, path_b,
        "different identifiers should cache to different files"
    );
}

/// Answers one identifier and counts the icon extractions.
struct FakeLookup {
    extractions: AtomicU32,
    theme: Mutex<Option<String>>,
}

impl AppLookup for FakeLookup {
    fn path_for_identifier(&self, identifier: &str) -> Option<String> {
        (identifier == "com.example.known").then(|| "/Applications/Known.app".to_owned())
    }

    fn icon_for_path(&self, _path: &str) -> anyhow::Result<Option<DynamicImage>> {
        self.extractions.fetch_add(1, Ordering::SeqCst);
        Ok(Some(test_image()))
    }

    fn icon_theme(&self) -> Option<String> {
        self.theme.lock().expect("not poisoned").clone()
    }
}

#[test]
fn the_resolver_asks_the_lookup_of_the_cache() {
    let tmp = TempDir::new().expect("temp dir");
    let lookup = Arc::new(FakeLookup {
        extractions: AtomicU32::new(0),
        theme: Mutex::default(),
    });
    let cache = Arc::new(IconCache::new(tmp.path().to_path_buf()).with_app_lookup(lookup.clone()));
    let resolver = AppIconResolver::new(cache);

    let path = resolver
        .resolve(&gid("test-gadget"), "com.example.known")
        .expect("a known identifier resolves");

    assert!(path.path().extension() == Some("webp".as_ref()));
    assert!(path.path().exists());
    assert_eq!(lookup.extractions.load(Ordering::SeqCst), 1);
    assert_eq!(
        resolver.resolve(&gid("test-gadget"), "com.example.unknown"),
        None
    );
}

#[test]
fn another_icon_theme_draws_the_icon_again() {
    let tmp = TempDir::new().expect("temp dir");
    let lookup = Arc::new(FakeLookup {
        extractions: AtomicU32::new(0),
        theme: Mutex::new(Some("Adwaita".to_owned())),
    });
    let cache = Arc::new(IconCache::new(tmp.path().to_path_buf()).with_app_lookup(lookup.clone()));
    let resolver = AppIconResolver::new(cache);
    let resolve = || {
        resolver
            .resolve(&gid("test-gadget"), "com.example.known")
            .expect("a known identifier resolves")
    };
    let first = resolve();

    *lookup.theme.lock().expect("not poisoned") = Some("Papirus".to_owned());

    assert_ne!(resolve(), first);
    assert_eq!(lookup.extractions.load(Ordering::SeqCst), 2);
}

#[test]
fn a_cache_without_a_lookup_resolves_nothing() {
    let tmp = TempDir::new().expect("temp dir");
    let cache = Arc::new(IconCache::new(tmp.path().to_path_buf()));
    let resolver = AppIconResolver::new(cache);

    assert_eq!(
        resolver.resolve(&gid("test-gadget"), "com.apple.finder"),
        None
    );
}
