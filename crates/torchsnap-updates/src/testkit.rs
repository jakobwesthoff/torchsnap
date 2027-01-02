// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Signed archives for the updater tests.
//!
//! Every test signs with a key pair generated for that test run. The
//! real release key never appears here; the one test against the real
//! format reads only public data from `tests/fixtures/updater/`.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::GzEncoder;
use tar::{EntryType, Header};

/// The real feed of release 0.16.0, as served on torchsnap.app. Its
/// `signature` is the real `.sig` of `Torchsnap.app.tar.gz`.
pub const REAL_FEED_0_16_0: &str = include_str!("../tests/fixtures/updater/release-0.16.0.json");

pub struct TestKey {
    public: minisign::PublicKey,
    secret: minisign::SecretKey,
}

impl TestKey {
    pub fn generate() -> Self {
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .expect("key generation only needs the system RNG");
        Self {
            public: pair.pk,
            secret: pair.sk,
        }
    }

    /// The public key in the form `packaging/updater/pubkey.txt` and the
    /// `tauri.conf.json` of releases up to 0.16 hold it: base64 of the
    /// minisign public key file.
    pub fn public_key_b64(&self) -> String {
        let text = self
            .public
            .to_box()
            .expect("an in-memory key always formats")
            .into_string();
        STANDARD.encode(text)
    }

    /// A signature in the feed's form: base64 of the `.minisig` file,
    /// prehashed, as the Tauri signer writes it.
    pub fn sign(&self, data: &[u8], trusted_comment: &str) -> String {
        let signature = minisign::sign(
            Some(&self.public),
            &self.secret,
            data,
            Some(trusted_comment),
            Some("signature from tauri secret key"),
        )
        .expect("signing with an unencrypted key cannot fail");
        STANDARD.encode(signature.into_string())
    }

    /// Signs with the trusted comment the Tauri signer writes.
    pub fn sign_for_version(&self, data: &[u8], version: &str) -> String {
        self.sign(
            data,
            &format!("timestamp:1793973459\tfile:Torchsnap.app.tar.gz\tversion:{version}"),
        )
    }
}

// =========================================================
// Archives
// =========================================================

/// One raw tar entry. The name goes into the header unchecked, so
/// tests can build entries `tar::Builder` would refuse (`..`, absolute
/// paths).
pub struct RawEntry {
    pub name: String,
    pub kind: EntryType,
    pub mode: u32,
    pub data: Vec<u8>,
    pub link: Option<String>,
}

impl RawEntry {
    pub fn dir(name: &str) -> Self {
        Self {
            name: name.to_string(),
            kind: EntryType::Directory,
            mode: 0o755,
            data: Vec::new(),
            link: None,
        }
    }

    pub fn file(name: &str, mode: u32, data: &[u8]) -> Self {
        Self {
            name: name.to_string(),
            kind: EntryType::Regular,
            mode,
            data: data.to_vec(),
            link: None,
        }
    }

    pub fn symlink(name: &str, target: &str) -> Self {
        Self {
            name: name.to_string(),
            kind: EntryType::Symlink,
            mode: 0o777,
            data: Vec::new(),
            link: Some(target.to_string()),
        }
    }
}

/// An uncompressed tar of `entries`, in order.
pub fn tar_bytes(entries: &[RawEntry]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for entry in entries {
        let mut header = Header::new_gnu();
        let name = entry.name.as_bytes();
        let slot = &mut header.as_gnu_mut().expect("a GNU header").name;
        assert!(name.len() < slot.len(), "test entry names stay short");
        slot[..name.len()].copy_from_slice(name);
        header.set_entry_type(entry.kind);
        header.set_mode(entry.mode);
        header.set_size(entry.data.len() as u64);
        if let Some(link) = &entry.link {
            header
                .set_link_name(link)
                .expect("test link names are plain");
        }
        header.set_cksum();
        builder
            .append(&header, entry.data.as_slice())
            .expect("writing to a Vec cannot fail");
    }
    builder.into_inner().expect("writing to a Vec cannot fail")
}

pub fn gzip(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder
        .write_all(bytes)
        .expect("writing to a Vec cannot fail");
    encoder.finish().expect("writing to a Vec cannot fail")
}

pub fn info_plist(version: &str, executable: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>{executable}</string>
  <key>CFBundleShortVersionString</key>
  <string>{version}</string>
</dict>
</plist>
"#
    )
    .into_bytes()
}

/// The entries of a minimal well-formed `Torchsnap.app` for `version`,
/// laid out as the Tauri bundler writes them (directories first).
pub fn bundle_entries(version: &str) -> Vec<RawEntry> {
    vec![
        RawEntry::dir("Torchsnap.app"),
        RawEntry::dir("Torchsnap.app/Contents"),
        RawEntry::file(
            "Torchsnap.app/Contents/Info.plist",
            0o644,
            &info_plist(version, "torchsnap"),
        ),
        RawEntry::dir("Torchsnap.app/Contents/MacOS"),
        RawEntry::file("Torchsnap.app/Contents/MacOS/torchsnap", 0o755, b"#!binary"),
    ]
}

pub fn bundle_archive(version: &str) -> Vec<u8> {
    gzip(&tar_bytes(&bundle_entries(version)))
}
