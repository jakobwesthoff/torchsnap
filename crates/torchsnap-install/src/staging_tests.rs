// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_services::gadget_source::source::{MAX_ASSET_BYTES, MAX_WASM_BYTES};
use torchsnap_gadget_services::gadget_source::test_helpers::{
    archive_with_manifest, write_archive, write_archive_declaring, write_archive_without_manifest,
};

fn gadget_manifest(id: &str) -> String {
    format!(
        r#"
            [gadget]
            id = "{id}"
            name = "Gadget {id}"
            description = "Test gadget {id}"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.17"
            "#
    )
}

fn staging() -> (tempfile::TempDir, StagingArea) {
    let root = tempfile::tempdir().expect("create temp cache dir");
    let area = StagingArea::new(root.path().join("install-staging"));
    (root, area)
}

fn staged_files(area: &StagingArea) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(area.dir())
        .map(|entries| entries.map(|e| e.expect("dir entry").path()).collect())
        .unwrap_or_default()
}

#[test]
fn the_size_limit_is_sixteen_mebibytes() {
    assert_eq!(MAX_ARCHIVE_BYTES, 16 * 1024 * 1024);
}

#[test]
fn staging_copies_the_archive_and_reads_its_manifest() {
    let (_root, area) = staging();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");

    let staged = area.stage(&archive).expect("staging should succeed");

    assert_eq!(staged.manifest().gadget.id.as_str(), "weather");
    assert!(staged.path().starts_with(area.dir()));
    assert_eq!(
        std::fs::read(staged.path()).expect("read staged copy"),
        std::fs::read(&archive).expect("read source")
    );
}

#[test]
fn an_archive_of_exactly_the_limit_is_accepted() {
    let (_root, area) = staging();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    let size = std::fs::metadata(&archive).expect("archive metadata").len();

    let staged = area.with_limit(size).stage(&archive);

    assert!(staged.is_ok(), "{:?}", staged.err());
}

#[test]
fn an_archive_one_byte_over_the_limit_is_rejected_without_leftovers() {
    let (_root, area) = staging();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    let size = std::fs::metadata(&archive).expect("archive metadata").len();
    let area = area.with_limit(size - 1);

    let error = area
        .stage(&archive)
        .expect_err("oversized archive must be rejected");

    assert!(format!("{error:#}").contains("larger than"));
    assert!(staged_files(&area).is_empty());
}

/// The archive is far below the archive cap while its component
/// inflates past the component cap, so only a look into the component
/// can refuse it.
#[test]
fn a_component_past_the_wasm_cap_is_rejected_at_staging_without_leftovers() {
    let (_root, area) = staging();
    let component = vec![0u8; MAX_WASM_BYTES as usize + 1];
    let (_src, archive) =
        write_archive(&gadget_manifest("weather"), &[("gadget.wasm", &component)]);
    let compressed = std::fs::metadata(&archive).expect("archive metadata").len();
    assert!(compressed < MAX_ARCHIVE_BYTES, "{compressed} bytes");

    let error = area
        .stage(&archive)
        .expect_err("an oversized component must be rejected");

    assert!(
        format!("{error:#}").contains(&format!(
            "exceeds the {MAX_WASM_BYTES}-byte decompressed size limit"
        )),
        "{error:#}"
    );
    assert!(staged_files(&area).is_empty());
}

#[test]
fn an_oversized_asset_is_rejected_at_staging_without_leftovers() {
    let (_root, area) = staging();
    let asset = vec![0u8; MAX_ASSET_BYTES as usize + 1];
    let (_src, archive) = write_archive(
        &gadget_manifest("weather"),
        &[("gadget.wasm", b"wasm"), ("data/over.bin", &asset)],
    );

    let error = area
        .stage(&archive)
        .expect_err("an oversized asset must be rejected");

    assert_eq!(
        format!("{error:#}"),
        format!(
            "check the staged gadget entries: gadget file `data/over.bin` exceeds the \
                 {MAX_ASSET_BYTES}-byte decompressed size limit"
        )
    );
    assert!(staged_files(&area).is_empty());
}

/// The entry walk runs before the component is inflated: the entries
/// context, not the component's, names the refusal.
#[test]
fn a_component_declaring_more_than_the_wasm_cap_is_refused_by_its_header() {
    let (_root, area) = staging();
    let (_src, archive) = write_archive_declaring(
        &gadget_manifest("weather"),
        "gadget.wasm",
        b"wasm",
        MAX_WASM_BYTES + 1,
    );

    let error = area
        .stage(&archive)
        .expect_err("an oversized component header must be rejected");

    assert!(
        format!("{error:#}").starts_with("check the staged gadget entries: "),
        "{error:#}"
    );
    assert!(staged_files(&area).is_empty());
}

#[test]
fn a_missing_component_entry_is_rejected_at_staging_without_leftovers() {
    let (_root, area) = staging();
    let (_src, archive) = write_archive(&gadget_manifest("weather"), &[]);

    let error = area
        .stage(&archive)
        .expect_err("an archive without its component must be rejected");

    assert!(
        format!("{error:#}").contains("read the gadget file `gadget.wasm` from the archive"),
        "{error:#}"
    );
    assert!(staged_files(&area).is_empty());
}

#[test]
fn an_invalid_archive_is_rejected_without_leftovers() {
    let (_root, area) = staging();
    let (_src, archive) = write_archive_without_manifest(&[("README.md", b"no manifest")]);

    assert!(area.stage(&archive).is_err());
    assert!(staged_files(&area).is_empty());
}

/// Opening a FIFO for reading waits for a writer, so a stage that opens
/// it plainly never returns. It runs on its own thread; after the
/// deadline the test opens the write end itself so the thread can end.
#[cfg(unix)]
#[test]
fn a_fifo_is_refused_without_waiting_for_a_writer() {
    let (root, area) = staging();
    let fifo = root.path().join("pipe.torchsnap");
    let c_path = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes())
        .expect("no NUL in the temp path");
    // SAFETY: `c_path` is a valid NUL-terminated path for the call.
    let made = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
    assert_eq!(made, 0, "mkfifo: {}", std::io::Error::last_os_error());

    let (done, outcome) = std::sync::mpsc::channel();
    let staging_fifo = fifo.clone();
    std::thread::spawn(move || {
        let result = area.stage(&staging_fifo).map(|_| ());
        done.send((result, area))
            .expect("the test waits for the outcome");
    });
    let Ok((result, area)) = outcome.recv_timeout(std::time::Duration::from_secs(10)) else {
        drop(std::fs::OpenOptions::new().write(true).open(&fifo));
        panic!("staging a FIFO did not return within 10 s");
    };

    let error = result.expect_err("a FIFO is no archive");
    assert!(
        format!("{error:#}").contains("not a regular file"),
        "{error:#}"
    );
    assert!(staged_files(&area).is_empty());
}

#[test]
fn a_directory_is_refused() {
    let (root, area) = staging();
    let dir = root.path().join("folder.torchsnap");
    std::fs::create_dir(&dir).expect("create the directory");

    let error = area.stage(&dir).expect_err("a directory is no archive");

    assert!(
        format!("{error:#}").contains("not a regular file"),
        "{error:#}"
    );
    assert!(staged_files(&area).is_empty());
}

#[test]
fn a_missing_source_file_is_an_error() {
    let (root, area) = staging();

    assert!(area.stage(&root.path().join("missing.torchsnap")).is_err());
}

/// Review and install read the staged copy, so changing the file
/// the user picked after staging changes nothing.
#[test]
fn the_staged_copy_is_independent_of_the_source() {
    let (_root, area) = staging();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    let staged = area.stage(&archive).expect("staging should succeed");
    let original = std::fs::read(staged.path()).expect("read staged copy");

    std::fs::write(&archive, b"swapped after review").expect("overwrite source");

    assert_eq!(
        std::fs::read(staged.path()).expect("read staged copy"),
        original
    );
}

#[test]
fn two_stagings_of_the_same_file_get_separate_copies() {
    let (_root, area) = staging();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");

    let first = area.stage(&archive).expect("first staging");
    let second = area.stage(&archive).expect("second staging");

    assert_ne!(first.path(), second.path());
}

#[test]
fn dropping_a_staged_archive_removes_the_copy() {
    let (_root, area) = staging();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    let staged = area.stage(&archive).expect("staging should succeed");
    let path = staged.path().to_path_buf();

    drop(staged);

    assert!(!path.exists());
}

#[test]
fn sweep_empties_the_staging_dir_and_nothing_else() {
    let (root, area) = staging();
    let (_src, archive) = archive_with_manifest("weather", "1.4.0", "");
    let _leftover = area.stage(&archive).expect("staging should succeed");
    let neighbour = root.path().join("keep.txt");
    std::fs::write(&neighbour, b"not staging").expect("write neighbour");

    area.sweep().expect("sweep should succeed");

    assert!(staged_files(&area).is_empty());
    assert!(neighbour.exists());
}

#[test]
fn sweep_without_a_staging_dir_does_nothing() {
    let (_root, area) = staging();

    area.sweep().expect("sweep should succeed");
}
