// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::io::Write as _;
use tar::{EntryType, Header};

use super::*;

struct Signer {
    public: minisign::PublicKey,
    secret: minisign::SecretKey,
}

impl Signer {
    fn new() -> Self {
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .expect("system RNG");
        Self {
            public: pair.pk,
            secret: pair.sk,
        }
    }

    fn public_key(&self) -> String {
        STANDARD.encode(self.public.to_box().expect("formats").into_string())
    }

    fn sign(&self, data: &[u8], version: &str) -> String {
        let comment = format!("timestamp:1\tfile:Torchsnap.app.tar.gz\tversion:{version}");
        let signature = minisign::sign(
            Some(&self.public),
            &self.secret,
            data,
            Some(&comment),
            Some("signature from tauri secret key"),
        )
        .expect("unencrypted key signs");
        STANDARD.encode(signature.into_string())
    }
}

fn append(builder: &mut tar::Builder<Vec<u8>>, name: &str, kind: EntryType, data: &[u8]) {
    let mut header = Header::new_gnu();
    header.set_path(name).expect("short path");
    header.set_entry_type(kind);
    let executable = kind == EntryType::Directory || name.ends_with("MacOS/torchsnap");
    header.set_mode(if executable { 0o755 } else { 0o644 });
    header.set_size(data.len() as u64);
    header.set_cksum();
    builder.append(&header, data).expect("a Vec takes writes");
}

/// A well-formed `Torchsnap.app` archive for `version`.
fn archive(version: &str) -> Vec<u8> {
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>torchsnap</string>\
             <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
    );
    let mut builder = tar::Builder::new(Vec::new());
    append(&mut builder, "Torchsnap.app", EntryType::Directory, b"");
    append(
        &mut builder,
        "Torchsnap.app/Contents",
        EntryType::Directory,
        b"",
    );
    append(
        &mut builder,
        "Torchsnap.app/Contents/Info.plist",
        EntryType::Regular,
        plist.as_bytes(),
    );
    append(
        &mut builder,
        "Torchsnap.app/Contents/MacOS",
        EntryType::Directory,
        b"",
    );
    append(
        &mut builder,
        "Torchsnap.app/Contents/MacOS/torchsnap",
        EntryType::Regular,
        b"binary",
    );
    let tar = builder.into_inner().expect("a Vec takes writes");
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(&tar).expect("a Vec takes writes");
    gzip.finish().expect("a Vec takes writes")
}

struct Files {
    dir: tempfile::TempDir,
    archive: String,
    signature: String,
}

fn files(archive: &[u8], signature: &str) -> Files {
    let dir = tempfile::tempdir().expect("temp dir");
    let archive_path = dir.path().join("Torchsnap.app.tar.gz");
    let signature_path = dir.path().join("Torchsnap.app.tar.gz.sig");
    std::fs::write(&archive_path, archive).expect("writes");
    std::fs::write(&signature_path, signature).expect("writes");
    Files {
        archive: archive_path.display().to_string(),
        signature: signature_path.display().to_string(),
        dir,
    }
}

fn args(files: &Files, version: &str) -> Vec<String> {
    vec![
        FLAG.into(),
        files.archive.clone(),
        files.signature.clone(),
        version.into(),
    ]
}

#[test]
fn a_normal_start_is_left_alone() {
    assert_eq!(run_with(&[], "key"), None);
    assert_eq!(run_with(&["--other".into(), "x".into()], "key"), None);
}

#[test]
fn a_good_archive_is_accepted() {
    let signer = Signer::new();
    let archive = archive("0.17.0");
    let files = files(&archive, &signer.sign(&archive, "0.17.0"));
    assert_eq!(
        run_with(&args(&files, "0.17.0"), &signer.public_key()),
        Some(0)
    );
    drop(files.dir);
}

#[test]
fn a_flipped_bit_is_refused() {
    let signer = Signer::new();
    let mut archive = archive("0.17.0");
    let signature = signer.sign(&archive, "0.17.0");
    let middle = archive.len() / 2;
    archive[middle] ^= 1;
    let files = files(&archive, &signature);
    assert_eq!(
        run_with(&args(&files, "0.17.0"), &signer.public_key()),
        Some(1)
    );
}

#[test]
fn another_key_is_refused() {
    let signer = Signer::new();
    let archive = archive("0.17.0");
    let files = files(&archive, &signer.sign(&archive, "0.17.0"));
    assert_eq!(
        run_with(&args(&files, "0.17.0"), &Signer::new().public_key()),
        Some(1)
    );
}

#[test]
fn a_version_other_than_the_signed_one_is_refused() {
    let signer = Signer::new();
    let archive = archive("0.17.0");
    let files = files(&archive, &signer.sign(&archive, "0.17.0"));
    assert_eq!(
        run_with(&args(&files, "0.18.0"), &signer.public_key()),
        Some(1)
    );
}

#[test]
fn a_signed_archive_the_extractor_refuses_is_refused() {
    // Signed correctly, but the bundle inside says another version.
    let signer = Signer::new();
    let archive = archive("0.16.0");
    let files = files(&archive, &signer.sign(&archive, "0.17.0"));
    assert_eq!(
        run_with(&args(&files, "0.17.0"), &signer.public_key()),
        Some(1)
    );
}

#[test]
fn an_unreadable_file_is_refused() {
    let signer = Signer::new();
    let archive = archive("0.17.0");
    let mut files = files(&archive, &signer.sign(&archive, "0.17.0"));
    files.archive = "/nonexistent/Torchsnap.app.tar.gz".into();
    assert_eq!(
        run_with(&args(&files, "0.17.0"), &signer.public_key()),
        Some(1)
    );
}

#[test]
fn missing_arguments_are_a_usage_error() {
    assert_eq!(
        run_with(&[FLAG.into(), "only-an-archive".into()], "key"),
        Some(USAGE_EXIT)
    );
}
