// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `torchsnap-sign-update --key-file K --version V --file ARCHIVE
//! --pubkey-file P`: writes `ARCHIVE.sig` (ADR 0086).
//!
//! The password comes from the environment only. A flag would show in
//! the process list and a file would be one more place for it to leak.
//! This process starts no children, so neither key nor password can
//! enter another process's environment.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use torchsnap_sign_update::{Request, sign_update};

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
    #[arg(long)]
    key_file: PathBuf,
    /// Version the archive is released as; lands in the signed comment.
    #[arg(long)]
    version: String,
    /// The `.app.tar.gz` to sign. The signature goes to `<file>.sig`.
    #[arg(long)]
    file: PathBuf,
    /// Public key file (`packaging/updater/pubkey.txt`), used to check the result.
    #[arg(long)]
    pubkey_file: PathBuf,
}

fn main() -> ExitCode {
    let args = Args::parse();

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
        key_file: &args.key_file,
        password: &password,
        version: &args.version,
        file: &args.file,
        pubkey_file: &args.pubkey_file,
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
