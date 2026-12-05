// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FeedBackend`: the update backend over Torchsnap's own feed.

/// The release key's public half, as base64 of the minisign public key
/// file. `packaging/updater/pubkey.txt` is its only source; a tool test
/// keeps that file equal to the key the Tauri app trusts.
pub const RELEASE_PUBLIC_KEY: &str = include_str!("../../../../packaging/updater/pubkey.txt");

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    #[test]
    fn embedded_key_is_the_release_key_98ae138837df1ac() {
        let text = String::from_utf8(STANDARD.decode(RELEASE_PUBLIC_KEY.trim()).unwrap()).unwrap();
        let mut lines = text.lines();
        assert_eq!(
            lines.next(),
            Some("untrusted comment: minisign public key: 98AE138837DF1AC")
        );
        // The key line is `Ed`, the 8-byte key id (little endian), then
        // the 32-byte Ed25519 key. The comment is not signed, so the
        // test reads the id from the key itself.
        let raw = STANDARD.decode(lines.next().unwrap()).unwrap();
        assert_eq!(raw.len(), 42);
        assert_eq!(&raw[..2], b"Ed");
        let key_id = u64::from_le_bytes(raw[2..10].try_into().unwrap());
        assert_eq!(format!("{key_id:X}"), "98AE138837DF1AC");
        minisign_verify::PublicKey::decode(&text).expect("the embedded key decodes");
    }
}
