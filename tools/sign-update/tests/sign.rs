// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the update archive signer. Every key here is a throwaway:
//! `fixtures/throwaway-tauri.key` was made once by the real
//! `tauri signer generate` with the password below and guards nothing.
//! The release key never appears in this repository's tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};
use tempfile::TempDir;
use torchsnap_sign_update::{Error, Request, TrustedComment, sign_update};

const PASSWORD: &str = "throwaway-test-pw";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// A scratch directory holding a copy of the sample archive under the
/// name a release would use.
struct Workspace {
    dir: TempDir,
    archive: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        let dir = TempDir::new().expect("a temp dir can be created");
        let archive = dir.path().join("Torchsnap.app.tar.gz");
        fs::write(&archive, b"pretend this is an app bundle archive\n")
            .expect("the archive can be written");
        Self { dir, archive }
    }

    fn sig_path(&self) -> PathBuf {
        let mut name = self.archive.clone().into_os_string();
        name.push(".sig");
        PathBuf::from(name)
    }
}

fn request<'a>(
    ws: &'a Workspace,
    key: &'a Path,
    pubkey: &'a Path,
    password: &'a str,
    version: &'a str,
) -> Request<'a> {
    Request {
        key_file: key,
        password,
        version,
        file: &ws.archive,
        pubkey_file: pubkey,
        timestamp: 1_794_000_000,
    }
}

/// The checks `tauri-plugin-updater` 2.14.1 makes in `verify_signature`
/// and `verify_signed_version` (`updater.rs`), reimplemented over
/// `minisign-verify`, the crate the plugin uses.
fn updater_accepts(
    archive: &[u8],
    signature_b64: &str,
    pubkey_b64: &str,
    announced: &str,
) -> Result<(), String> {
    let decode = |text: &str| -> Result<String, String> {
        let bytes = STANDARD.decode(text.trim()).map_err(|e| e.to_string())?;
        String::from_utf8(bytes).map_err(|e| e.to_string())
    };
    let public_key = PublicKey::decode(&decode(pubkey_b64)?).map_err(|e| e.to_string())?;
    let signature = Signature::decode(&decode(signature_b64)?).map_err(|e| e.to_string())?;
    public_key
        .verify(archive, &signature, true)
        .map_err(|e| e.to_string())?;
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .ok_or("no signed version")?;
    if signed == announced {
        Ok(())
    } else {
        Err(format!("signed {signed}, announced {announced}"))
    }
}

/// A throwaway pair generated in `ws`, the secret key as raw minisign text
/// without a password and the public key in base64 as Tauri writes it.
/// The fixture key is encrypted, and deriving its key costs a few hundred
/// milliseconds in a test build. Tests about the signature's shape or the
/// order of the checks take this pair; the tests about the password keep
/// the fixture key.
fn plain_pair(ws: &Workspace) -> (PathBuf, PathBuf) {
    let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
        .expect("a pair can be generated");
    let key = ws.dir.path().join("plain.key");
    fs::write(&key, pair.sk.to_box(None).expect("box").to_string()).unwrap();
    let pubkey = ws.dir.path().join("plain.pub");
    fs::write(
        &pubkey,
        STANDARD.encode(pair.pk.to_box().expect("box").to_string()),
    )
    .unwrap();
    (key, pubkey)
}

#[test]
fn a_signed_archive_passes_the_updater_checks() {
    let ws = Workspace::new();
    let key = fixture("throwaway-tauri.key");
    let pubkey = fixture("throwaway-tauri.key.pub");

    let written =
        sign_update(&request(&ws, &key, &pubkey, PASSWORD, "0.17.0")).expect("signing works");

    assert_eq!(written, ws.sig_path());
    let signature = fs::read_to_string(&written).expect("the .sig exists");
    let pubkey_b64 = fs::read_to_string(&pubkey).expect("the public key exists");
    let archive = fs::read(&ws.archive).expect("the archive exists");
    updater_accepts(&archive, &signature, &pubkey_b64, "0.17.0").expect("the updater accepts it");
}

#[test]
fn the_signature_is_the_base64_of_a_whole_prehashed_minisign_box() {
    let ws = Workspace::new();
    let (key, pubkey) = plain_pair(&ws);
    sign_update(&request(&ws, &key, &pubkey, "", "0.17.0")).expect("signing works");

    let signature = fs::read_to_string(ws.sig_path()).expect("the .sig exists");
    assert!(
        !signature.contains('\n') || signature.trim_end().lines().count() == 1,
        "one base64 line, not the box text"
    );
    let text = String::from_utf8(STANDARD.decode(signature.trim()).expect("valid base64"))
        .expect("utf-8 box");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines.len(),
        4,
        "untrusted comment, signature, trusted comment, global signature: {lines:?}"
    );
    assert_eq!(
        lines[0],
        "untrusted comment: signature from tauri secret key"
    );
    assert!(lines[2].starts_with("trusted comment: "));
    let raw = STANDARD
        .decode(lines[1])
        .expect("the signature line is base64");
    assert_eq!(
        &raw[..2],
        b"ED",
        "prehashed algorithm, as the live signature has"
    );
}

#[test]
fn the_trusted_comment_has_timestamp_file_and_version_in_that_order_separated_by_tabs() {
    let ws = Workspace::new();
    let (key, pubkey) = plain_pair(&ws);
    sign_update(&request(&ws, &key, &pubkey, "", "0.17.0-beta.1")).expect("signing works");

    let text = String::from_utf8(
        STANDARD
            .decode(fs::read_to_string(ws.sig_path()).unwrap().trim())
            .unwrap(),
    )
    .unwrap();
    let trusted = text
        .lines()
        .nth(2)
        .and_then(|l| l.strip_prefix("trusted comment: "))
        .expect("trusted comment");
    assert_eq!(
        trusted,
        "timestamp:1794000000\tfile:Torchsnap.app.tar.gz\tversion:0.17.0-beta.1"
    );
}

#[test]
fn the_comment_parser_reads_the_published_0_16_0_signature_comment() {
    // The trusted comment of the 0.16.0 signature in the public
    // `latest.json`, as `spike-updater.md` recorded it.
    let published = "timestamp:1793973459\tfile:Torchsnap.app.tar.gz\tversion:0.16.0";
    let parsed = TrustedComment::parse(published).expect("the published comment parses");
    assert_eq!(parsed.timestamp, 1_793_973_459);
    assert_eq!(parsed.file, "Torchsnap.app.tar.gz");
    assert_eq!(parsed.version, "0.16.0");
    assert_eq!(
        parsed.render(),
        published,
        "same field names, order and tab separators"
    );
}

#[test]
fn the_comment_parser_rejects_other_shapes() {
    for bad in [
        "",
        "timestamp:1",
        "file:a\ttimestamp:1\tversion:1.0.0",
        "timestamp:x\tfile:a\tversion:1.0.0",
        "timestamp:1\tfile:a\tversion:1.0.0\textra:1",
        "timestamp:1 file:a version:1.0.0",
    ] {
        assert!(
            TrustedComment::parse(bad).is_err(),
            "{bad:?} must not parse"
        );
    }
}

#[test]
fn the_real_tauri_cli_signature_has_the_same_shape_as_ours() {
    // `sample.tar.gz.tauri-cli.sig` was written by `tauri signer sign
    // --app-version 9.9.9` over `sample.tar.gz` with the throwaway key.
    let cli_signature =
        fs::read_to_string(fixture("sample.tar.gz.tauri-cli.sig")).expect("fixture exists");
    let pubkey_b64 =
        fs::read_to_string(fixture("throwaway-tauri.key.pub")).expect("fixture exists");
    let sample = fs::read(fixture("sample.tar.gz")).expect("fixture exists");
    updater_accepts(&sample, &cli_signature, &pubkey_b64, "9.9.9")
        .expect("our verifier accepts the CLI's output");

    let dir = TempDir::new().unwrap();
    let archive = dir.path().join("sample.tar.gz");
    fs::copy(fixture("sample.tar.gz"), &archive).unwrap();
    let key = fixture("throwaway-tauri.key");
    let pubkey = fixture("throwaway-tauri.key.pub");
    let ours = sign_update(&Request {
        key_file: &key,
        password: PASSWORD,
        version: "9.9.9",
        file: &archive,
        pubkey_file: &pubkey,
        timestamp: 1_794_769_968,
    })
    .expect("signing works");

    let box_text = |b64: &str| String::from_utf8(STANDARD.decode(b64.trim()).unwrap()).unwrap();
    let (theirs, ours) = (
        box_text(&cli_signature),
        box_text(&fs::read_to_string(ours).unwrap()),
    );
    let shape = |text: &str| -> Vec<String> {
        text.lines()
            .enumerate()
            .map(|(i, line)| match i {
                0 | 2 => line.to_string(),
                _ => format!("<{} base64 chars>", line.len()),
            })
            .collect()
    };
    assert_eq!(shape(&ours), shape(&theirs));
    assert_eq!(ours.ends_with('\n'), theirs.ends_with('\n'));
}

#[test]
fn a_wrong_password_fails_without_writing_a_signature() {
    let ws = Workspace::new();
    let key = fixture("throwaway-tauri.key");
    let pubkey = fixture("throwaway-tauri.key.pub");
    let err = sign_update(&request(&ws, &key, &pubkey, "not-the-password", "0.17.0"))
        .expect_err("must fail");
    assert!(matches!(err, Error::WrongPassword), "{err:?}");
    assert!(!ws.sig_path().exists());
}

#[test]
fn a_missing_or_malformed_version_fails_without_writing_a_signature() {
    let ws = Workspace::new();
    let key = fixture("throwaway-tauri.key");
    let pubkey = fixture("throwaway-tauri.key.pub");
    for bad in ["", "1.0.0\tfile:evil", "1.0.0\nx", "v 1", "1.0.0 "] {
        let err = sign_update(&request(&ws, &key, &pubkey, PASSWORD, bad)).expect_err("must fail");
        assert!(matches!(err, Error::InvalidVersion), "{bad:?}: {err:?}");
        assert!(!ws.sig_path().exists(), "{bad:?}");
    }
}

#[test]
fn a_missing_key_file_fails_without_writing_a_signature() {
    let ws = Workspace::new();
    let key = ws.dir.path().join("absent.key");
    let pubkey = fixture("throwaway-tauri.key.pub");
    let err = sign_update(&request(&ws, &key, &pubkey, PASSWORD, "0.17.0")).expect_err("must fail");
    assert!(matches!(err, Error::ReadKey(_)), "{err:?}");
    assert!(!ws.sig_path().exists());
}

#[test]
fn a_key_file_that_is_no_key_fails() {
    let ws = Workspace::new();
    let key = ws.dir.path().join("garbage.key");
    fs::write(&key, "this is not a key\n").unwrap();
    let pubkey = fixture("throwaway-tauri.key.pub");
    let err = sign_update(&request(&ws, &key, &pubkey, PASSWORD, "0.17.0")).expect_err("must fail");
    assert!(matches!(err, Error::KeyFormat(_)), "{err:?}");
}

#[test]
fn an_unreadable_archive_fails_without_writing_a_signature() {
    let ws = Workspace::new();
    fs::remove_file(&ws.archive).unwrap();
    let (key, pubkey) = plain_pair(&ws);
    let err = sign_update(&request(&ws, &key, &pubkey, "", "0.17.0")).expect_err("must fail");
    assert!(matches!(err, Error::ReadArchive(_)), "{err:?}");
    assert!(!ws.sig_path().exists());
}

#[test]
fn a_public_key_of_another_pair_fails_the_self_check_and_leaves_no_signature() {
    let ws = Workspace::new();
    let (key, _) = plain_pair(&ws);
    // A second throwaway pair, generated here: the signature is valid
    // for `key` but not for this public key.
    let other = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
        .expect("a pair can be generated");
    let other_pub = ws.dir.path().join("other.pub");
    let pk_text = other.pk.to_box().expect("box").to_string();
    fs::write(&other_pub, STANDARD.encode(pk_text)).unwrap();

    let err = sign_update(&request(&ws, &key, &other_pub, "", "0.17.0")).expect_err("must fail");
    assert!(matches!(err, Error::VerifyFailed), "{err:?}");
    assert!(!ws.sig_path().exists());
}

#[test]
fn a_failed_run_keeps_an_existing_signature() {
    let ws = Workspace::new();
    fs::write(ws.sig_path(), "previous").unwrap();
    let key = fixture("throwaway-tauri.key");
    let pubkey = fixture("throwaway-tauri.key.pub");
    sign_update(&request(&ws, &key, &pubkey, "wrong", "0.17.0")).expect_err("must fail");
    assert_eq!(fs::read_to_string(ws.sig_path()).unwrap(), "previous");
}

#[test]
fn an_unencrypted_throwaway_key_in_raw_minisign_text_works_too() {
    let ws = Workspace::new();
    let (key, pubkey) = plain_pair(&ws);
    sign_update(&request(&ws, &key, &pubkey, "", "1.2.3")).expect("signing works");
}

// =========================================================
// Command line
// =========================================================

fn tool() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_torchsnap-sign-update"));
    // Nothing from the developer's shell may leak a real password into a test.
    cmd.env_remove("TORCHSNAP_UPDATER_KEY_PASSWORD");
    cmd
}

fn cli_args(cmd: &mut Command, ws: &Workspace, key: &Path, version: &str) {
    cmd.args(["--key-file"])
        .arg(key)
        .args(["--version", version, "--file"])
        .arg(&ws.archive)
        .arg("--pubkey-file")
        .arg(fixture("throwaway-tauri.key.pub"));
}

#[test]
fn the_command_line_signs_with_the_password_from_the_environment() {
    let ws = Workspace::new();
    let mut cmd = tool();
    cli_args(&mut cmd, &ws, &fixture("throwaway-tauri.key"), "0.17.0");
    let out = cmd
        .env("TORCHSNAP_UPDATER_KEY_PASSWORD", PASSWORD)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.sig_path().exists());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.contains(&fs::read_to_string(ws.sig_path()).unwrap()),
        "the signature is not echoed"
    );
}

#[test]
fn the_tauri_password_variable_is_ignored() {
    let ws = Workspace::new();
    let mut cmd = tool();
    cli_args(&mut cmd, &ws, &fixture("throwaway-tauri.key"), "0.17.0");
    let out = cmd
        .env("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", PASSWORD)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!ws.sig_path().exists());
}

#[test]
fn the_command_line_has_no_password_flag() {
    let ws = Workspace::new();
    let mut cmd = tool();
    cli_args(&mut cmd, &ws, &fixture("throwaway-tauri.key"), "0.17.0");
    let out = cmd.args(["--password", PASSWORD]).output().unwrap();
    assert!(!out.status.success());
    assert!(!ws.sig_path().exists());
}

#[test]
fn the_error_for_a_wrong_password_leaks_neither_password_nor_key_text() {
    let ws = Workspace::new();
    let key = fixture("throwaway-tauri.key");
    let key_text = fs::read_to_string(&key).unwrap();
    let decoded_key = String::from_utf8(STANDARD.decode(key_text.trim()).unwrap()).unwrap();
    let secret = "hunter2-not-the-password";

    let mut cmd = tool();
    cli_args(&mut cmd, &ws, &key, "0.17.0");
    let out = cmd
        .env("TORCHSNAP_UPDATER_KEY_PASSWORD", secret)
        .output()
        .unwrap();

    assert!(!out.status.success());
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        all.contains("password"),
        "the message names the failure class: {all}"
    );
    assert!(!all.contains(secret));
    for fragment in [key_text.trim(), decoded_key.lines().nth(1).unwrap()] {
        for window in fragment.as_bytes().windows(12).step_by(6) {
            let piece = std::str::from_utf8(window).unwrap();
            assert!(!all.contains(piece), "key text fragment {piece:?} leaked");
        }
    }
    assert!(!ws.sig_path().exists());
}

#[test]
fn the_command_line_needs_a_version() {
    let ws = Workspace::new();
    let out = tool()
        .arg("--key-file")
        .arg(fixture("throwaway-tauri.key"))
        .arg("--file")
        .arg(&ws.archive)
        .arg("--pubkey-file")
        .arg(fixture("throwaway-tauri.key.pub"))
        .env("TORCHSNAP_UPDATER_KEY_PASSWORD", PASSWORD)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!ws.sig_path().exists());
}

// =========================================================
// Throwaway key generation
// =========================================================

#[test]
fn a_generated_test_key_signs_and_its_public_half_verifies() {
    let ws = Workspace::new();
    let keys = ws.dir.path().join("keys");

    let output = tool()
        .arg("--generate-test-key")
        .arg(&keys)
        .output()
        .expect("the tool runs");
    assert!(output.status.success(), "{output:?}");

    let key = keys.join("test.key");
    let pubkey = keys.join("test.key.pub");
    sign_update(&request(&ws, &key, &pubkey, "", "9.0.1")).expect("the pair signs and verifies");

    // The updater reads the public key as base64 of the minisign file.
    let pub_text = fs::read_to_string(&pubkey).unwrap();
    let decoded = String::from_utf8(STANDARD.decode(pub_text.trim()).unwrap()).unwrap();
    PublicKey::decode(&decoded).expect("the public key decodes like the updater's");
    let raw = STANDARD
        .decode(decoded.lines().nth(1).expect("a key line"))
        .expect("the key line is base64");
    assert_eq!(&raw[..2], b"Ed", "an Ed25519 key, as the release key is");
}

#[test]
fn generating_a_test_key_never_overwrites_an_existing_one() {
    let ws = Workspace::new();
    let keys = ws.dir.path().join("keys");
    fs::create_dir_all(&keys).unwrap();
    fs::write(keys.join("test.key"), "precious").unwrap();

    let output = tool()
        .arg("--generate-test-key")
        .arg(&keys)
        .output()
        .expect("the tool runs");

    assert!(!output.status.success());
    assert_eq!(
        fs::read_to_string(keys.join("test.key")).unwrap(),
        "precious"
    );
}
