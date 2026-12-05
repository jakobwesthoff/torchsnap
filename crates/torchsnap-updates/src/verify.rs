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

use torchsnap_core::error::Cause;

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
#[path = "verify_tests.rs"]
mod tests;
