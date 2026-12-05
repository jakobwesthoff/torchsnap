// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::fs::PermissionsExt as _;

use tar::EntryType;

use super::*;
use crate::testkit::{RawEntry, bundle_archive, bundle_entries, gzip, info_plist, tar_bytes};

/// A fresh staging directory inside a scratch directory, so tests can
/// check that the staging directory itself is gone after a failure
/// and that nothing landed beside it.
struct Scratch {
    root: tempfile::TempDir,
}

impl Scratch {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("staging")).unwrap();
        Self { root }
    }

    fn staging(&self) -> PathBuf {
        self.root.path().join("staging")
    }

    /// Everything in the scratch directory besides `staging`.
    fn strays(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.root.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| *path != self.staging())
            .collect()
    }
}

fn mode(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o7777
}

/// Runs `extract` on `entries` and asserts it fails, leaves no
/// staging directory and writes nothing next to it.
fn assert_rejected(entries: Vec<RawEntry>) -> ExtractError {
    let scratch = Scratch::new();
    let archive = gzip(&tar_bytes(&entries));
    let error =
        extract(&archive, &scratch.staging(), "0.17.0").expect_err("the archive must be rejected");
    assert!(!scratch.staging().exists(), "staging must be removed");
    assert_eq!(scratch.strays(), Vec::<PathBuf>::new());
    error
}

fn with(mut entries: Vec<RawEntry>, extra: RawEntry) -> Vec<RawEntry> {
    entries.push(extra);
    entries
}

// =========================================================
// A well-formed bundle
// =========================================================

#[test]
fn unpacks_a_bundle_and_returns_its_path() {
    let scratch = Scratch::new();
    let staged = extract(&bundle_archive("0.17.0"), &scratch.staging(), "0.17.0").unwrap();
    assert_eq!(staged, scratch.staging().join("Torchsnap.app"));
    assert_eq!(
        std::fs::read(staged.join("Contents/MacOS/torchsnap")).unwrap(),
        b"#!binary"
    );
    assert_eq!(mode(&staged), 0o755);
    assert_eq!(mode(&staged.join("Contents/MacOS/torchsnap")), 0o755);
    assert_eq!(mode(&staged.join("Contents/Info.plist")), 0o644);
}

#[test]
fn staged_root_is_0755_whatever_the_archive_says() {
    let mut entries = bundle_entries("0.17.0");
    entries[0].mode = 0o700;
    let scratch = Scratch::new();
    let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
    assert_eq!(mode(&staged), 0o755);
}

#[test]
fn masks_setuid_setgid_and_sticky_bits() {
    let mut entries = bundle_entries("0.17.0");
    entries[4].mode = 0o6755;
    entries[3].mode = 0o1755;
    let scratch = Scratch::new();
    let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
    assert_eq!(mode(&staged.join("Contents/MacOS/torchsnap")), 0o755);
    assert_eq!(mode(&staged.join("Contents/MacOS")), 0o755);
}

#[test]
fn masks_group_and_world_write_bits() {
    let mut entries = bundle_entries("0.17.0");
    entries[1].mode = 0o777;
    entries[2].mode = 0o666;
    entries[4].mode = 0o777;
    let scratch = Scratch::new();
    let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
    assert_eq!(mode(&staged.join("Contents")), 0o755);
    assert_eq!(mode(&staged.join("Contents/Info.plist")), 0o644);
    assert_eq!(mode(&staged.join("Contents/MacOS/torchsnap")), 0o755);
}

#[test]
fn applies_read_only_directory_modes_after_their_contents() {
    let mut entries = bundle_entries("0.17.0");
    entries[3].mode = 0o555;
    let scratch = Scratch::new();
    let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
    assert_eq!(mode(&staged.join("Contents/MacOS")), 0o555);
    assert!(staged.join("Contents/MacOS/torchsnap").is_file());
    // Let the temp dir clean up.
    std::fs::set_permissions(
        staged.join("Contents/MacOS"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
}

#[test]
fn creates_parents_missing_from_the_archive() {
    let entries = vec![
        RawEntry::dir("Torchsnap.app"),
        RawEntry::file(
            "Torchsnap.app/Contents/Info.plist",
            0o644,
            &info_plist("0.17.0", "torchsnap"),
        ),
        RawEntry::file("Torchsnap.app/Contents/MacOS/torchsnap", 0o755, b"bin"),
    ];
    let scratch = Scratch::new();
    let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
    assert!(staged.join("Contents/MacOS/torchsnap").is_file());
}

#[test]
fn reads_gnu_long_names() {
    let long_dir = format!("Torchsnap.app/Contents/Resources/{}", "a".repeat(120));
    let mut builder = tar::Builder::new(Vec::new());
    builder
        .append_data(
            &mut tar_header(EntryType::Directory, 0o755, 0),
            &long_dir,
            std::io::empty(),
        )
        .unwrap();
    builder
        .append_data(
            &mut tar_header(EntryType::Regular, 0o644, 4),
            format!("{long_dir}/file"),
            &b"data"[..],
        )
        .unwrap();
    let mut bytes = tar_bytes(&bundle_entries("0.17.0"));
    // Drop the two end-of-archive blocks, then append the long entries.
    bytes.truncate(bytes.len() - 1024);
    bytes.extend(builder.into_inner().unwrap());
    let scratch = Scratch::new();
    let staged = extract(&gzip(&bytes), &scratch.staging(), "0.17.0").unwrap();
    assert_eq!(
        std::fs::read(scratch.staging().join(&long_dir).join("file")).unwrap(),
        b"data"
    );
    assert!(staged.is_dir());
}

fn tar_header(kind: EntryType, mode: u32, size: u64) -> tar::Header {
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(kind);
    header.set_mode(mode);
    header.set_size(size);
    header
}

// =========================================================
// Rejected layouts (release plan 9.7)
// =========================================================

#[test]
fn rejects_a_parent_dir_component() {
    let error = assert_rejected(with(
        bundle_entries("0.17.0"),
        RawEntry::file("Torchsnap.app/../evil", 0o644, b"x"),
    ));
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_leading_parent_dir() {
    let error = assert_rejected(vec![RawEntry::file("../evil", 0o644, b"x")]);
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_an_absolute_entry() {
    let target = std::env::temp_dir().join(format!("torchsnap-evil-{}", std::process::id()));
    let error = assert_rejected(with(
        bundle_entries("0.17.0"),
        RawEntry::file(target.to_str().unwrap(), 0o644, b"x"),
    ));
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    assert!(!target.exists());
}

#[test]
fn rejects_a_current_dir_component() {
    let error = assert_rejected(vec![RawEntry::dir("./Torchsnap.app")]);
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_symlink_to_root() {
    let error = assert_rejected(with(
        bundle_entries("0.17.0"),
        RawEntry::symlink("Torchsnap.app/Contents/Resources", "/"),
    ));
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_symlink_inside_the_bundle() {
    let error = assert_rejected(with(
        bundle_entries("0.17.0"),
        RawEntry::symlink("Torchsnap.app/Contents/current", "MacOS"),
    ));
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_hard_link() {
    let mut link = RawEntry::file("Torchsnap.app/Contents/copy", 0o644, b"");
    link.kind = EntryType::Link;
    link.link = Some("Torchsnap.app/Contents/Info.plist".into());
    let error = assert_rejected(with(bundle_entries("0.17.0"), link));
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_fifo() {
    let mut fifo = RawEntry::file("Torchsnap.app/Contents/pipe", 0o644, b"");
    fifo.kind = EntryType::Fifo;
    let error = assert_rejected(with(bundle_entries("0.17.0"), fifo));
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_two_top_level_directories() {
    let error = assert_rejected(with(bundle_entries("0.17.0"), RawEntry::dir("Other.app")));
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_flat_archive() {
    // The layout an old client would mangle: it drops the first
    // component of every entry.
    let error = assert_rejected(vec![
        RawEntry::dir("Contents"),
        RawEntry::file(
            "Contents/Info.plist",
            0o644,
            &info_plist("0.17.0", "torchsnap"),
        ),
    ]);
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_root_that_is_not_an_app() {
    let error = assert_rejected(vec![
        RawEntry::dir("Torchsnap"),
        RawEntry::dir("Torchsnap/Contents"),
    ]);
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_root_that_is_a_file() {
    let error = assert_rejected(vec![RawEntry::file("Torchsnap.app", 0o755, b"x")]);
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

#[test]
fn rejects_a_duplicate_file() {
    let error = assert_rejected(with(
        bundle_entries("0.17.0"),
        RawEntry::file("Torchsnap.app/Contents/MacOS/torchsnap", 0o755, b"again"),
    ));
    assert!(matches!(error, ExtractError::Io(_)), "{error:?}");
}

#[test]
fn rejects_an_empty_archive() {
    let error = assert_rejected(vec![]);
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
}

// =========================================================
// Rejected content
// =========================================================

#[test]
fn rejects_a_plist_version_that_differs_from_the_signed_one() {
    let error = assert_rejected(bundle_entries("0.16.0"));
    assert!(matches!(error, ExtractError::Bundle(_)), "{error:?}");
}

#[test]
fn accepts_a_plist_version_with_a_leading_v() {
    let scratch = Scratch::new();
    let staged = extract(&bundle_archive("0.17.0"), &scratch.staging(), "v0.17.0");
    assert!(staged.is_ok(), "{staged:?}");
}

#[test]
fn rejects_a_bundle_without_info_plist() {
    let mut entries = bundle_entries("0.17.0");
    entries.remove(2);
    let error = assert_rejected(entries);
    assert!(
        matches!(&error, ExtractError::BundleFile { file, .. } if file == "Contents/Info.plist"),
        "{error:?}"
    );
    assert!(torchsnap_base::error::find_source::<plist::Error>(&error).is_some());
}

#[test]
fn rejects_a_missing_executable() {
    let mut entries = bundle_entries("0.17.0");
    entries.remove(4);
    let error = assert_rejected(entries);
    assert!(
        matches!(&error, ExtractError::BundleFile { file, .. } if file == "executable torchsnap"),
        "{error:?}"
    );
    let io = torchsnap_base::error::find_source::<io::Error>(&error)
        .expect("the io error is the source");
    assert_eq!(io.kind(), io::ErrorKind::NotFound);
}

#[test]
fn rejects_an_executable_without_execute_permission() {
    let mut entries = bundle_entries("0.17.0");
    entries[4].mode = 0o644;
    let error = assert_rejected(entries);
    assert!(matches!(error, ExtractError::Bundle(_)), "{error:?}");
}

#[test]
fn rejects_an_executable_name_with_a_path() {
    let mut entries = bundle_entries("0.17.0");
    entries[2] = RawEntry::file(
        "Torchsnap.app/Contents/Info.plist",
        0o644,
        &info_plist("0.17.0", "../MacOS/torchsnap"),
    );
    let error = assert_rejected(entries);
    assert!(matches!(error, ExtractError::Bundle(_)), "{error:?}");
}

// =========================================================
// Broken archives
// =========================================================

#[test]
fn rejects_a_truncated_gzip() {
    let scratch = Scratch::new();
    let archive = bundle_archive("0.17.0");
    let error = extract(&archive[..archive.len() / 2], &scratch.staging(), "0.17.0")
        .expect_err("half an archive must fail");
    assert!(matches!(error, ExtractError::Corrupt(_)), "{error:?}");
    assert!(!scratch.staging().exists());
}

#[test]
fn rejects_bytes_that_are_not_gzip() {
    let scratch = Scratch::new();
    let error = extract(b"PK\x03\x04 a zip", &scratch.staging(), "0.17.0").expect_err("not a gzip");
    assert!(matches!(error, ExtractError::Corrupt(_)), "{error:?}");
    assert!(!scratch.staging().exists());
}

#[test]
fn rejects_an_archive_that_unpacks_beyond_the_limit() {
    let scratch = Scratch::new();
    let mut entries = bundle_entries("0.17.0");
    entries.push(RawEntry::file(
        "Torchsnap.app/Contents/Resources.bin",
        0o644,
        &vec![0_u8; 4096],
    ));
    let error = extract_with_limits(
        &gzip(&tar_bytes(&entries)),
        &scratch.staging(),
        "0.17.0",
        &Limits {
            unpacked_bytes: 4000,
            ..LIMITS
        },
    )
    .expect_err("4 KiB of zeros exceed a 4000-byte limit");
    assert!(matches!(error, ExtractError::TooLarge), "{error:?}");
    assert!(!scratch.staging().exists());
}

/// A GNU long-name record is read into memory before its entry is
/// seen, so only the cap on the decompressed stream bounds it.
#[test]
fn rejects_a_stream_that_decompresses_beyond_the_cap() {
    let scratch = Scratch::new();
    let mut builder = tar::Builder::new(Vec::new());
    builder
        .append_data(
            &mut tar_header(EntryType::Regular, 0o644, 1),
            format!("Torchsnap.app/{}", "a".repeat(64 * 1024)),
            &b"x"[..],
        )
        .unwrap();
    let mut bytes = tar_bytes(&bundle_entries("0.17.0"));
    bytes.truncate(bytes.len() - 1024);
    bytes.extend(builder.into_inner().unwrap());
    let error = extract_with_limits(
        &gzip(&bytes),
        &scratch.staging(),
        "0.17.0",
        &Limits {
            stream_bytes: 32 * 1024,
            ..LIMITS
        },
    )
    .expect_err("64 KiB of name exceed a 32 KiB stream");
    assert!(matches!(error, ExtractError::TooLarge), "{error:?}");
    assert!(!scratch.staging().exists());
}

#[test]
fn rejects_more_entries_than_the_cap() {
    let scratch = Scratch::new();
    let mut entries = bundle_entries("0.17.0");
    for index in 0..3 {
        entries.push(RawEntry::file(
            &format!("Torchsnap.app/Contents/extra-{index}"),
            0o644,
            b"x",
        ));
    }
    let error = extract_with_limits(
        &gzip(&tar_bytes(&entries)),
        &scratch.staging(),
        "0.17.0",
        &Limits {
            entries: 7,
            ..LIMITS
        },
    )
    .expect_err("8 entries exceed a cap of 7");
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    assert!(!scratch.staging().exists());
}

#[test]
fn accepts_exactly_the_entry_cap() {
    let scratch = Scratch::new();
    let entries = bundle_entries("0.17.0");
    let count = entries.len();
    let staged = extract_with_limits(
        &gzip(&tar_bytes(&entries)),
        &scratch.staging(),
        "0.17.0",
        &Limits {
            entries: count,
            ..LIMITS
        },
    );
    assert!(staged.is_ok(), "{staged:?}");
}

#[test]
fn rejects_a_path_longer_than_the_cap() {
    let long = format!("Torchsnap.app/Contents/{}", "a".repeat(MAX_PATH_BYTES));
    let mut builder = tar::Builder::new(Vec::new());
    builder
        .append_data(
            &mut tar_header(EntryType::Regular, 0o644, 1),
            &long,
            &b"x"[..],
        )
        .unwrap();
    let mut bytes = tar_bytes(&bundle_entries("0.17.0"));
    bytes.truncate(bytes.len() - 1024);
    bytes.extend(builder.into_inner().unwrap());
    let scratch = Scratch::new();
    let error = extract(&gzip(&bytes), &scratch.staging(), "0.17.0")
        .expect_err("the path is longer than the cap");
    assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    assert!(!scratch.staging().exists());
    assert_eq!(scratch.strays(), Vec::<PathBuf>::new());
}

// =========================================================
// The real release archive
// =========================================================

/// Unpacks the real 0.16.0 archive. Run with
/// `TORCHSNAP_REAL_UPDATE_ARCHIVE=<path to Torchsnap.app.tar.gz>
/// cargo test -p torchsnap-updates real_0_16_0_archive -- --ignored`.
#[test]
#[ignore = "needs the real 0.16.0 archive on disk"]
fn real_0_16_0_archive_unpacks_under_the_allowlist() {
    let path = std::env::var("TORCHSNAP_REAL_UPDATE_ARCHIVE")
        .expect("TORCHSNAP_REAL_UPDATE_ARCHIVE names the archive");
    let archive = std::fs::read(path).unwrap();
    let scratch = Scratch::new();
    let staged = extract(&archive, &scratch.staging(), "0.16.0").unwrap();
    assert_eq!(mode(&staged), 0o755);
    assert!(staged.join("Contents/MacOS/torchsnap").is_file());
}
