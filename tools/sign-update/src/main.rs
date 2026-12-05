// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `torchsnap-sign-update --key-file K --version V --file ARCHIVE
//! --pubkey-file P`: writes `ARCHIVE.sig` (ADR 0080).
//!
//! The password comes from the environment only. A flag would show in
//! the process list and a file would be one more place for it to leak.
//! This process starts no children, so neither key nor password can
//! enter another process's environment.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use torchsnap_sign_update::{Request, generate_test_key, sign_update};

/// Checked in this order. The Tauri name stays valid so `release.env`
/// keeps working unchanged.
const PASSWORD_VARIABLES: [&str; 2] = [
    "TORCHSNAP_UPDATER_KEY_PASSWORD",
    "TAURI_SIGNING_PRIVATE_KEY_PASSWORD",
];

#[derive(Parser)]
#[command(about = "Sign an update archive the way `tauri signer sign` does")]
struct Args {
    /// Updater private key file (the Tauri key format).
    #[arg(long, required_unless_present = "generate_test_key")]
    key_file: Option<PathBuf>,
    /// Version the archive is released as; lands in the signed comment.
    #[arg(long, required_unless_present = "generate_test_key")]
    version: Option<String>,
    /// The `.app.tar.gz` to sign. The signature goes to `<file>.sig`.
    #[arg(long, required_unless_present = "generate_test_key")]
    file: Option<PathBuf>,
    /// Public key file (`packaging/updater/pubkey.txt`), used to check the result.
    #[arg(long, required_unless_present = "generate_test_key")]
    pubkey_file: Option<PathBuf>,
    /// Write a throwaway key pair without a password to this directory and
    /// stop. Only the update rehearsal uses it.
    #[arg(
        long,
        value_name = "DIR",
        conflicts_with_all = ["key_file", "version", "file", "pubkey_file"]
    )]
    generate_test_key: Option<PathBuf>,
}

fn main() -> ExitCode {
    let args = Args::parse();

    if let Some(dir) = &args.generate_test_key {
        return match generate_test_key(dir) {
            Ok((key, pubkey)) => {
                println!("wrote {} and {}", key.display(), pubkey.display());
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("sign-update: {err}");
                ExitCode::FAILURE
            }
        };
    }
    // clap guarantees these four whenever no key is generated.
    let (Some(key_file), Some(version), Some(file), Some(pubkey_file)) =
        (&args.key_file, &args.version, &args.file, &args.pubkey_file)
    else {
        unreachable!("clap requires the signing arguments without --generate-test-key");
    };

    // An unset password means a key made without one. The tool must
    // never fall back to asking on a terminal, so it passes "" instead.
    let password = PASSWORD_VARIABLES
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .unwrap_or_default();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is after 1970")
        .as_secs();

    let request = Request {
        key_file,
        password: &password,
        version,
        file,
        pubkey_file,
        timestamp,
    };
    match sign_update(&request) {
        Ok(path) => {
            println!("wrote {}", path.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("sign-update: {err}");
            ExitCode::FAILURE
        }
    }
}
