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

/// The real feed of release 0.16.0, as served on torchsnap.app. Its
/// `signature` is the real `.sig` of `Torchsnap.app.tar.gz`.
pub const REAL_FEED_0_16_0: &str = include_str!("../../tests/fixtures/updater/release-0.16.0.json");

pub struct TestKey {
    public: minisign::PublicKey,
    secret: minisign::SecretKey,
}

impl TestKey {
    pub fn generate() -> Self {
        let pair = minisign::KeyPair::generate_unencrypted_keypair()
            .expect("key generation only needs the system RNG");
        Self {
            public: pair.pk,
            secret: pair.sk,
        }
    }

    /// The public key in the form `tauri.conf.json` and
    /// `packaging/updater/pubkey.txt` hold it: base64 of the minisign
    /// public key file.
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
