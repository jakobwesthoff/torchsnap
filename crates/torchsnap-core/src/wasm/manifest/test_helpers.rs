// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shared test fixtures for manifest unit tests.

/// Build a minimal valid manifest TOML, optionally appending extra
/// sections. Used by every manifest sub-module's test suite to avoid
/// repeating the full required-field boilerplate.
pub fn minimal(extra: &str) -> String {
    format!(
        r#"
        [gadget]
        id = "test-gadget"
        name = "Test Gadget"
        description = "A test gadget"
        version = "0.1.0"
        wasm = "test.wasm"
        icon = "heroicons:beaker"
        {extra}
        "#
    )
}

// =========================================================
// `.torchsnap` archive fixtures
//
// Install, staging and source tests need real archives on disk.
// Each builder writes the zip into its own temp dir and returns that
// dir alongside the path; the file lives as long as the `TempDir`.
// =========================================================

/// Write a `.torchsnap` archive with the given `manifest.toml` and
/// extra entries.
pub fn write_archive(
    manifest_toml: &str,
    files: &[(&str, &[u8])],
) -> (tempfile::TempDir, std::path::PathBuf) {
    let mut entries = vec![("manifest.toml", manifest_toml.as_bytes())];
    entries.extend_from_slice(files);
    write_archive_without_manifest(&entries)
}

/// Write a zip archive with exactly the given entries, which lets a
/// test leave out `manifest.toml`.
pub fn write_archive_without_manifest(
    files: &[(&str, &[u8])],
) -> (tempfile::TempDir, std::path::PathBuf) {
    use std::io::{Cursor, Write as _};
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buf);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        for (path, contents) in files {
            writer.start_file(*path, options).expect("start file entry");
            writer.write_all(contents).expect("write file");
        }

        writer.finish().expect("finalize zip");
    }

    let dir = tempfile::tempdir().expect("create temp dir");
    let archive_path = dir.path().join("gadget.torchsnap");
    std::fs::write(&archive_path, buf.into_inner()).expect("write archive");

    (dir, archive_path)
}

/// Write an archive with the given `manifest.toml` and one more entry,
/// `name`, that holds `content` and declares `declared` bytes of
/// uncompressed size in both of its headers. `ZipWriter` writes true
/// sizes, so the zip64 size fields of the entry are patched in place. For
/// tests of readers that must not trust the size an archive claims.
pub fn write_archive_declaring(
    manifest_toml: &str,
    name: &str,
    content: &[u8],
    declared: u64,
) -> (tempfile::TempDir, std::path::PathBuf) {
    use std::io::{Cursor, Write as _};

    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buf);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .large_file(true);
        writer.start_file("manifest.toml", options).expect("start");
        writer.write_all(manifest_toml.as_bytes()).expect("write");
        writer.start_file(name, options).expect("start");
        writer.write_all(content).expect("write");
        writer.finish().expect("finish");
    }
    let mut bytes = buf.into_inner();

    // The zip64 extra field is `01 00 10 00`, then the uncompressed and
    // the compressed size as 8 bytes each. The manifest's fields hold its
    // own length, so only a field that carries `content.len()` twice
    // belongs to the entry.
    let truth = (content.len() as u64).to_le_bytes();
    let mut patched = 0;
    let mut at = 0;
    while at + 20 <= bytes.len() {
        if bytes[at..at + 4] == [0x01, 0x00, 0x10, 0x00]
            && bytes[at + 4..at + 12] == truth
            && bytes[at + 12..at + 20] == truth
        {
            bytes[at + 4..at + 12].copy_from_slice(&declared.to_le_bytes());
            patched += 1;
        }
        at += 1;
    }
    assert!(patched >= 1, "the entry's zip64 size fields were found");

    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("gadget.torchsnap");
    std::fs::write(&path, bytes).expect("write archive");
    (dir, path)
}

/// Write a loadable gadget archive with the given id and version,
/// `extra_toml` appended to the manifest (typically a `[permissions]`
/// or `[storage]` section) and a placeholder WASM entry.
pub fn archive_with_manifest(
    id: &str,
    version: &str,
    extra_toml: &str,
) -> (tempfile::TempDir, std::path::PathBuf) {
    let manifest = format!(
        r#"
        [gadget]
        id = "{id}"
        name = "Gadget {id}"
        description = "Test gadget {id}"
        version = "{version}"
        wasm = "gadget.wasm"
        icon = "heroicons:beaker"
        {extra_toml}
        "#
    );
    write_archive(&manifest, &[("gadget.wasm", b"fake wasm")])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wasm::source::{ArchiveSource, GadgetSource};

    #[test]
    fn archive_with_manifest_opens_with_the_given_identity() {
        let (_dir, path) = archive_with_manifest("weather", "1.4.0", "");

        let source = ArchiveSource::open(&path).expect("archive should open");
        let gadget = &source.manifest().gadget;
        assert_eq!(gadget.id.as_str(), "weather");
        assert_eq!(gadget.version, "1.4.0");
        assert_eq!(
            source.read_wasm().expect("wasm entry should exist"),
            b"fake wasm"
        );
    }

    #[test]
    fn archive_with_manifest_appends_extra_sections() {
        let (_dir, path) = archive_with_manifest(
            "weather",
            "1.4.0",
            r#"
            [permissions.http]
            origins = ["https://api.example.com"]
            "#,
        );

        let source = ArchiveSource::open(&path).expect("archive should open");
        let permissions = source
            .manifest()
            .permissions
            .as_ref()
            .expect("permissions section should parse");
        assert_eq!(
            permissions.http.as_ref().expect("http section").origins,
            vec!["https://api.example.com"]
        );
    }

    #[test]
    fn write_archive_without_manifest_has_no_manifest_entry() {
        let (_dir, path) = write_archive_without_manifest(&[("gadget.wasm", b"wasm")]);

        assert!(ArchiveSource::open(&path).is_err());
    }
}
