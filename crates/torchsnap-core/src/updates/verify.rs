// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The minisign check of a downloaded archive and its signed version.
//!
//! A port of `verify_signature` and `verify_signed_version` of
//! `tauri-plugin-updater` 2.14.1 (`src/updater.rs`), with
//! `requireSignedVersion` always on, as `tauri.conf.json` sets it for
//! the Tauri app. Installed 0.16.x apps verify the same archive with
//! that code, so both accept and reject the same releases.
//!
//! Key and signature are each base64 of a whole minisign text file. The
//! signature is accepted in the prehashed (`ED`) and the legacy (`Ed`)
//! algorithm, as the plugin accepts both.

use std::str::FromStr as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};
use semver::Version;

use crate::error::Cause;

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    /// Key or signature is not base64 of a minisign text file. `what`
    /// names the part that failed to decode.
    #[error("malformed key or signature: {what}")]
    Malformed {
        what: &'static str,
        #[source]
        source: Cause,
    },
    /// The signature does not verify: wrong key, other data, an edited
    /// trusted comment.
    #[error("signature check failed")]
    Invalid(#[source] minisign_verify::Error),
    /// The trusted comment carries no `version:` field.
    #[error("the signature names no version")]
    MissingSignedVersion,
    /// The archive was signed for another version than the feed names.
    #[error("the archive was signed for version {signed}, the feed announces {announced}")]
    SignedVersionMismatch { signed: String, announced: String },
}

/// Checks that `data` was signed by `public_key_b64` for exactly
/// `announced_version`.
pub fn verify_archive(
    data: &[u8],
    signature_b64: &str,
    public_key_b64: &str,
    announced_version: &str,
) -> Result<(), VerifyError> {
    let public_key =
        PublicKey::decode(&base64_to_text(public_key_b64.trim())?).map_err(|error| {
            VerifyError::Malformed {
                what: "public key",
                source: Box::new(error),
            }
        })?;
    let signature = Signature::decode(&base64_to_text(signature_b64.trim())?).map_err(|error| {
        VerifyError::Malformed {
            what: "signature",
            source: Box::new(error),
        }
    })?;

    public_key
        .verify(data, &signature, true)
        .map_err(VerifyError::Invalid)?;

    // The trusted comment is covered by the global signature that
    // `verify` checked, so only now can its `version:` be believed.
    verify_signed_version(signature.trusted_comment(), announced_version)
}

/// The feed is unsigned. Comparing its version with the signed one is
/// what stops a feed from pairing a new version number with an older,
/// genuinely signed archive.
fn verify_signed_version(trusted_comment: &str, announced: &str) -> Result<(), VerifyError> {
    let signed = trusted_comment
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .ok_or(VerifyError::MissingSignedVersion)?;

    // Semver equality lets `v1.2.3` match `1.2.3`; anything that is not
    // semver on both sides is compared literally, as the plugin does.
    let matches = match (
        Version::from_str(signed.trim_start_matches('v')),
        Version::from_str(announced.trim_start_matches('v')),
    ) {
        (Ok(signed), Ok(announced)) => signed == announced,
        _ => signed == announced,
    };

    if matches {
        Ok(())
    } else {
        Err(VerifyError::SignedVersionMismatch {
            signed: signed.to_string(),
            announced: announced.to_string(),
        })
    }
}

fn base64_to_text(encoded: &str) -> Result<String, VerifyError> {
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|error| VerifyError::Malformed {
            what: "not base64",
            source: Box::new(error),
        })?;
    String::from_utf8(bytes).map_err(|error| VerifyError::Malformed {
        what: "not UTF-8 text",
        source: Box::new(error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::find_source;
    use crate::updates::testkit::{REAL_FEED_0_16_0, TestKey};

    const DATA: &[u8] = b"pretend this is Torchsnap.app.tar.gz";

    #[test]
    fn accepts_a_valid_signature_for_the_announced_version() {
        let key = TestKey::generate();
        let signature = key.sign_for_version(DATA, "0.17.0");
        verify_archive(DATA, &signature, &key.public_key_b64(), "0.17.0")
            .expect("a valid signature for the announced version verifies");
    }

    #[test]
    fn rejects_an_archive_with_one_flipped_bit() {
        let key = TestKey::generate();
        let signature = key.sign_for_version(DATA, "0.17.0");
        let mut tampered = DATA.to_vec();
        tampered[3] ^= 0x01;
        assert!(matches!(
            verify_archive(&tampered, &signature, &key.public_key_b64(), "0.17.0"),
            Err(VerifyError::Invalid(_))
        ));
    }

    #[test]
    fn rejects_a_truncated_archive() {
        let key = TestKey::generate();
        let signature = key.sign_for_version(DATA, "0.17.0");
        assert!(matches!(
            verify_archive(
                &DATA[..DATA.len() - 1],
                &signature,
                &key.public_key_b64(),
                "0.17.0"
            ),
            Err(VerifyError::Invalid(_))
        ));
    }

    #[test]
    fn rejects_a_signature_made_with_another_key() {
        let signer = TestKey::generate();
        let trusted = TestKey::generate();
        let signature = signer.sign_for_version(DATA, "0.17.0");
        let error = verify_archive(DATA, &signature, &trusted.public_key_b64(), "0.17.0")
            .expect_err("another key's signature must not verify");
        assert!(matches!(error, VerifyError::Invalid(_)), "{error:?}");
        assert_eq!(
            crate::error::Chain(&error).to_string(),
            "signature check failed: \
             The signature was created with a different key than the one provided"
        );
    }

    #[test]
    fn rejects_a_signature_without_a_signed_version() {
        let key = TestKey::generate();
        let signature = key.sign(DATA, "timestamp:1793973459\tfile:Torchsnap.app.tar.gz");
        assert!(matches!(
            verify_archive(DATA, &signature, &key.public_key_b64(), "0.17.0"),
            Err(VerifyError::MissingSignedVersion)
        ));
    }

    #[test]
    fn rejects_a_signed_version_that_differs_from_the_feed() {
        let key = TestKey::generate();
        let signature = key.sign_for_version(DATA, "0.16.0");
        let error = verify_archive(DATA, &signature, &key.public_key_b64(), "0.17.0")
            .expect_err("the signed version differs");
        assert!(
            matches!(
                &error,
                VerifyError::SignedVersionMismatch { signed, announced }
                    if signed == "0.16.0" && announced == "0.17.0"
            ),
            "{error:?}"
        );
    }

    #[test]
    fn treats_a_leading_v_as_the_same_version() {
        let key = TestKey::generate();
        let signature = key.sign_for_version(DATA, "v0.17.0");
        verify_archive(DATA, &signature, &key.public_key_b64(), "0.17.0")
            .expect("a leading v on the signed version is ignored");
        let signature = key.sign_for_version(DATA, "0.17.0");
        verify_archive(DATA, &signature, &key.public_key_b64(), "v0.17.0")
            .expect("a leading v on the announced version is ignored");
    }

    #[test]
    fn compares_non_semver_versions_literally() {
        let key = TestKey::generate();
        let signature = key.sign_for_version(DATA, "nightly");
        verify_archive(DATA, &signature, &key.public_key_b64(), "nightly")
            .expect("equal non-semver versions match");
        assert!(matches!(
            verify_archive(DATA, &signature, &key.public_key_b64(), "0.17.0"),
            Err(VerifyError::SignedVersionMismatch { .. })
        ));
    }

    #[test]
    fn reads_the_version_among_other_trusted_comment_fields() {
        let key = TestKey::generate();
        let signature = key.sign(
            DATA,
            "timestamp:1\tversion:0.17.0\tfile:Torchsnap.app.tar.gz\textra:yes",
        );
        verify_archive(DATA, &signature, &key.public_key_b64(), "0.17.0")
            .expect("the version is found among the other fields");
    }

    #[test]
    fn an_edited_trusted_comment_fails_the_signature_not_the_version_check() {
        // The trusted comment is covered by the global signature, so a
        // feed cannot relabel an old archive by editing the comment.
        let key = TestKey::generate();
        let signature = key.sign_for_version(DATA, "0.16.0");
        let text = String::from_utf8(STANDARD.decode(&signature).unwrap()).unwrap();
        let edited = STANDARD.encode(text.replace("version:0.16.0", "version:0.17.0"));
        assert!(matches!(
            verify_archive(DATA, &edited, &key.public_key_b64(), "0.17.0"),
            Err(VerifyError::Invalid(_))
        ));
    }

    #[test]
    fn rejects_a_signature_that_is_not_base64() {
        let key = TestKey::generate();
        let error = verify_archive(DATA, "not base64!", &key.public_key_b64(), "0.17.0")
            .expect_err("the signature is no base64");
        assert!(matches!(error, VerifyError::Malformed { .. }), "{error:?}");
        assert!(find_source::<base64::DecodeError>(&error).is_some());
    }

    #[test]
    fn rejects_a_signature_that_is_not_utf8() {
        let key = TestKey::generate();
        let signature = STANDARD.encode([0xff, 0xfe, 0x00]);
        let error = verify_archive(DATA, &signature, &key.public_key_b64(), "0.17.0")
            .expect_err("the signature is no UTF-8");
        assert!(matches!(error, VerifyError::Malformed { .. }), "{error:?}");
        assert!(find_source::<std::string::FromUtf8Error>(&error).is_some());
    }

    #[test]
    fn rejects_a_public_key_that_is_not_a_minisign_key() {
        let key = TestKey::generate();
        let signature = key.sign_for_version(DATA, "0.17.0");
        let bogus_key = STANDARD.encode("untrusted comment: nothing\nAAAA\n");
        let error = verify_archive(DATA, &signature, &bogus_key, "0.17.0")
            .expect_err("the key is no minisign key");
        assert!(
            matches!(
                error,
                VerifyError::Malformed {
                    what: "public key",
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(find_source::<minisign_verify::Error>(&error).is_some());
    }

    // =========================================================
    // The real release format
    // =========================================================

    fn real_signature() -> String {
        let feed: serde_json::Value = serde_json::from_str(REAL_FEED_0_16_0).unwrap();
        feed["platforms"]["darwin-aarch64"]["signature"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn real_0_16_0_signature_decodes_and_matches_the_release_key() {
        // Without the 57 MiB archive the signature cannot verify, but the
        // error tells how far the check got: a key id mismatch reports
        // "different key", a decode problem `Malformed`. Only a format
        // the decoder reads, made by the embedded key, reaches the
        // signature itself.
        let error = verify_archive(
            b"",
            &real_signature(),
            crate::updates::engine::RELEASE_PUBLIC_KEY,
            "0.16.0",
        )
        .expect_err("empty data cannot match the real archive");
        assert!(matches!(error, VerifyError::Invalid(_)), "{error:?}");
        assert_eq!(
            crate::error::Chain(&error).to_string(),
            "signature check failed: The signature verification failed"
        );
    }

    #[test]
    fn real_0_16_0_signature_is_prehashed_with_the_tauri_trusted_comment() {
        let text = String::from_utf8(STANDARD.decode(real_signature()).unwrap()).unwrap();
        let signature = minisign_verify::Signature::decode(&text).unwrap();
        assert_eq!(
            signature.trusted_comment(),
            "timestamp:1793973459\tfile:Torchsnap.app.tar.gz\tversion:0.16.0"
        );
        // The second line holds the algorithm, `ED` for prehashed, then
        // the key id and the signature.
        let line = text.lines().nth(1).unwrap();
        let raw = STANDARD.decode(line).unwrap();
        assert_eq!(&raw[..2], b"ED");
    }

    /// Verifies the real 0.16.0 archive with the embedded key. Run with
    /// `TORCHSNAP_REAL_UPDATE_ARCHIVE=<path to Torchsnap.app.tar.gz>
    /// cargo test -p torchsnap-core real_0_16_0_archive -- --ignored`.
    #[test]
    #[ignore = "needs the real 0.16.0 archive on disk"]
    fn real_0_16_0_archive_verifies_with_the_embedded_key() {
        let path = std::env::var("TORCHSNAP_REAL_UPDATE_ARCHIVE")
            .expect("TORCHSNAP_REAL_UPDATE_ARCHIVE names the archive");
        let data = std::fs::read(path).unwrap();
        verify_archive(
            &data,
            &real_signature(),
            crate::updates::engine::RELEASE_PUBLIC_KEY,
            "0.16.0",
        )
        .expect("the real archive verifies");
    }
}
