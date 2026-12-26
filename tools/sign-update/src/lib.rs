// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Signs the update archive of a release the way `tauri signer sign`
//! does, so an installed app checks it with the updater it already has
//! (ADR 0024).
//!
//! The updater downloads `Torchsnap.app.tar.gz`, decodes the feed's
//! `signature` (base64 of a minisign signature file) and the pinned
//! public key, verifies the archive bytes and only then reads the
//! `version:` field of the trusted comment. Both the algorithm
//! (prehashed `ED`) and that comment layout are therefore part of the
//! contract with every installed app, which is why the tool checks its
//! own output with the verifier crate the updater uses before it writes
//! anything.
//!
//! No error here carries key text or the password. Messages name the
//! file path and the class of failure.

use std::fmt;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// What the signature's untrusted comment says. `tauri signer sign`
/// writes the same text, and it is the only line a human reads when
/// they open a `.sig`.
const UNTRUSTED_COMMENT: &str = "signature from tauri secret key";

// =========================================================
// Errors
// =========================================================

#[derive(Debug)]
pub enum Error {
    ReadKey(PathBuf),
    KeyFormat(PathBuf),
    WrongPassword,
    InvalidVersion,
    ReadArchive(PathBuf),
    ReadPublicKey(PathBuf),
    PublicKeyFormat(PathBuf),
    SignFailed,
    VerifyFailed,
    WriteSignature(PathBuf),
    TrustedComment,
    KeyDirectory(PathBuf),
    KeyExists(PathBuf),
    WriteKey(PathBuf),
    GenerateFailed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::ReadKey(path) => write!(f, "cannot read the key file {}", path.display()),
            Error::KeyFormat(path) => write!(f, "{} is not a minisign secret key", path.display()),
            Error::WrongPassword => write!(f, "the key password is wrong"),
            Error::InvalidVersion => write!(
                f,
                "the version must be a non-empty semver-like string without whitespace"
            ),
            Error::ReadArchive(path) => write!(f, "cannot read the archive {}", path.display()),
            Error::ReadPublicKey(path) => {
                write!(f, "cannot read the public key file {}", path.display())
            }
            Error::PublicKeyFormat(path) => {
                write!(f, "{} is not a base64 minisign public key", path.display())
            }
            Error::SignFailed => write!(f, "signing failed"),
            Error::VerifyFailed => write!(
                f,
                "the new signature does not verify against the public key and version, nothing was written"
            ),
            Error::WriteSignature(path) => {
                write!(f, "cannot write the signature to {}", path.display())
            }
            Error::TrustedComment => {
                write!(f, "the trusted comment is not timestamp, file and version")
            }
            Error::KeyDirectory(path) => {
                write!(f, "cannot create the key directory {}", path.display())
            }
            Error::KeyExists(path) => {
                write!(
                    f,
                    "{} exists already, it is never overwritten",
                    path.display()
                )
            }
            Error::WriteKey(path) => write!(f, "cannot write the key to {}", path.display()),
            Error::GenerateFailed => write!(f, "generating the key pair failed"),
        }
    }
}

impl std::error::Error for Error {}

// =========================================================
// Trusted comment
// =========================================================

/// The signed comment of an update signature. The updater splits it at
/// tabs and takes the `version:` field; the other two fields are what
/// the Tauri CLI also writes.
#[derive(Debug, PartialEq, Eq)]
pub struct TrustedComment {
    pub timestamp: u64,
    pub file: String,
    pub version: String,
}

impl TrustedComment {
    pub fn render(&self) -> String {
        format!(
            "timestamp:{}\tfile:{}\tversion:{}",
            self.timestamp, self.file, self.version
        )
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let mut fields = text.split('\t');
        let timestamp = fields
            .next()
            .and_then(|f| f.strip_prefix("timestamp:"))
            .and_then(|v| v.parse().ok());
        let file = fields.next().and_then(|f| f.strip_prefix("file:"));
        let version = fields.next().and_then(|f| f.strip_prefix("version:"));
        match (timestamp, file, version, fields.next()) {
            (Some(timestamp), Some(file), Some(version), None) => Ok(Self {
                timestamp,
                file: file.to_string(),
                version: version.to_string(),
            }),
            _ => Err(Error::TrustedComment),
        }
    }
}

/// The version also lands inside a tab separated comment, so anything
/// that could add a field or a line is refused.
fn version_is_plain(version: &str) -> bool {
    !version.is_empty()
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
}

// =========================================================
// Signing
// =========================================================

pub struct Request<'a> {
    pub key_file: &'a Path,
    /// Empty for a key made without a password.
    pub password: &'a str,
    pub version: &'a str,
    pub file: &'a Path,
    /// Base64 of the minisign public key file, the form of
    /// `plugins.updater.pubkey`.
    pub pubkey_file: &'a Path,
    /// Unix seconds for the trusted comment.
    pub timestamp: u64,
}

/// Signs `request.file`, checks the result like the updater does and
/// writes `<file>.sig`. Returns the path written.
pub fn sign_update(request: &Request) -> Result<PathBuf, Error> {
    if !version_is_plain(request.version) {
        return Err(Error::InvalidVersion);
    }

    let secret_key = load_secret_key(request.key_file, request.password)?;
    let public_key_b64 = fs::read_to_string(request.pubkey_file)
        .map_err(|_| Error::ReadPublicKey(request.pubkey_file.to_path_buf()))?;
    let archive =
        fs::read(request.file).map_err(|_| Error::ReadArchive(request.file.to_path_buf()))?;

    let file_name = request
        .file
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::ReadArchive(request.file.to_path_buf()))?;
    let comment = TrustedComment {
        timestamp: request.timestamp,
        file: file_name.to_string(),
        version: request.version.to_string(),
    }
    .render();

    // minisign's `sign` hashes the data first (algorithm `ED`), the form
    // the Tauri CLI and so every earlier release signature use.
    let signature_box = minisign::sign(
        None,
        &secret_key,
        Cursor::new(&archive),
        Some(&comment),
        Some(UNTRUSTED_COMMENT),
    )
    .map_err(|_| Error::SignFailed)?;
    let signature_b64 = STANDARD.encode(signature_box.to_string());

    // Checking before writing keeps a bad run from leaving a `.sig` that
    // `release-feed` or a hurried copy could still pick up.
    verify_like_the_updater(
        &archive,
        &signature_b64,
        &public_key_b64,
        request.version,
        request.pubkey_file,
    )?;

    let sig_path = sig_path_for(request.file);
    fs::write(&sig_path, &signature_b64).map_err(|_| Error::WriteSignature(sig_path.clone()))?;
    Ok(sig_path)
}

fn sig_path_for(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".sig");
    PathBuf::from(name)
}

/// Reads the key as the Tauri CLI writes it (base64 of the minisign key
/// file) or as plain minisign text, and decrypts it.
fn load_secret_key(path: &Path, password: &str) -> Result<minisign::SecretKey, Error> {
    let raw = fs::read_to_string(path).map_err(|_| Error::ReadKey(path.to_path_buf()))?;
    let text = if raw.trim_start().starts_with("untrusted comment:") {
        raw
    } else {
        let bytes = STANDARD
            .decode(raw.trim())
            .map_err(|_| Error::KeyFormat(path.to_path_buf()))?;
        String::from_utf8(bytes).map_err(|_| Error::KeyFormat(path.to_path_buf()))?
    };
    if text.lines().count() < 2 {
        return Err(Error::KeyFormat(path.to_path_buf()));
    }

    let key_box = minisign::SecretKeyBox::from_string(&text)
        .map_err(|_| Error::KeyFormat(path.to_path_buf()))?;
    match key_box.clone().into_secret_key(Some(password.to_string())) {
        Ok(key) => Ok(key),
        Err(err) if matches!(err.kind(), minisign::ErrorKind::Verify) => Err(Error::WrongPassword),
        // A key made without a password has no encryption to undo; the
        // call above refuses it, this one takes it.
        Err(_) => key_box
            .into_unencrypted_secret_key()
            .map_err(|_| Error::KeyFormat(path.to_path_buf())),
    }
}

/// The updater's `verify_signature` and `verify_signed_version`
/// (`tauri-plugin-updater` 2.14.1), in the same order: both inputs are
/// base64 of minisign files, the archive bytes are verified with legacy
/// signatures allowed, and only then is the version read from the
/// trusted comment.
fn verify_like_the_updater(
    archive: &[u8],
    signature_b64: &str,
    public_key_b64: &str,
    version: &str,
    pubkey_path: &Path,
) -> Result<(), Error> {
    let decode = |text: &str| -> Option<String> {
        String::from_utf8(STANDARD.decode(text.trim()).ok()?).ok()
    };
    let public_key = decode(public_key_b64)
        .and_then(|text| minisign_verify::PublicKey::decode(&text).ok())
        .ok_or_else(|| Error::PublicKeyFormat(pubkey_path.to_path_buf()))?;
    let signature = decode(signature_b64)
        .and_then(|text| minisign_verify::Signature::decode(&text).ok())
        .ok_or(Error::VerifyFailed)?;

    public_key
        .verify(archive, &signature, true)
        .map_err(|_| Error::VerifyFailed)?;

    let signed =
        TrustedComment::parse(signature.trusted_comment()).map_err(|_| Error::VerifyFailed)?;
    if signed.version == version {
        Ok(())
    } else {
        Err(Error::VerifyFailed)
    }
}

// =========================================================
// Throwaway keys
// =========================================================

/// File names `generate_test_key` writes below its directory.
pub const TEST_KEY_FILE: &str = "test.key";
pub const TEST_PUBKEY_FILE: &str = "test.key.pub";

/// Writes a key pair without a password to `dir`, in the forms of the
/// release key: the secret key and the public key are each the base64 of
/// a minisign key file, so `sign_update` and the updater read them like
/// the real ones. The update rehearsal trusts this pair through
/// `TORCHSNAP_UPDATE_PUBKEY`, and nothing else should use it.
///
/// An existing file is never replaced: the rehearsal's directory is
/// fresh, and a path that already holds a key could be a real one.
pub fn generate_test_key(dir: &Path) -> Result<(PathBuf, PathBuf), Error> {
    fs::create_dir_all(dir).map_err(|_| Error::KeyDirectory(dir.to_path_buf()))?;
    let key_path = dir.join(TEST_KEY_FILE);
    let pubkey_path = dir.join(TEST_PUBKEY_FILE);
    for path in [&key_path, &pubkey_path] {
        if path.exists() {
            return Err(Error::KeyExists(path.clone()));
        }
    }

    // Ed25519 is what the release key is and what installed apps verify.
    let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
        .map_err(|_| Error::GenerateFailed)?;
    let secret = pair
        .sk
        .to_box(Some("throwaway key of the update rehearsal"))
        .map_err(|_| Error::GenerateFailed)?;
    let public = pair.pk.to_box().map_err(|_| Error::GenerateFailed)?;

    write_new(&key_path, &STANDARD.encode(secret.to_string()))?;
    write_new(&pubkey_path, &STANDARD.encode(public.to_string()))?;
    Ok((key_path, pubkey_path))
}

fn write_new(path: &Path, text: &str) -> Result<(), Error> {
    use std::io::Write as _;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|_| Error::WriteKey(path.to_path_buf()))
}
