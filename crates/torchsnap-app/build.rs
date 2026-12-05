// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Gives the binary the git hash it reports through the control channel's
//! `info` as `TORCHSNAP_GIT_HASH`.

// A build script talks to cargo through stdout and runs git: the app's
// bans on `println!` and blocking process calls are for the running app.
#![expect(
    clippy::disallowed_macros,
    clippy::disallowed_methods,
    reason = "a build script reports to cargo on stdout and runs git"
)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let git_hash = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=TORCHSNAP_GIT_HASH={git_hash}");

    // Cargo reruns a build script only when a watched path changes, so
    // without these the hash stays at the commit of the first build. A
    // debug build gets the same treatment as a release one: the hash tells
    // a test which binary it talks to.
    for path in git_head_paths() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The files git changes when HEAD of this checkout moves: `HEAD`, the
/// branch ref it names, `packed-refs`, and this worktree's reflog
/// `logs/HEAD`. Git appends to the reflog on every commit, reset and
/// checkout here, also when a commit turns a ref that lived only in
/// `packed-refs` into a loose file, which was not there to be watched.
///
/// Only existing files are returned, because cargo reruns a build
/// script on every build while one of its `rerun-if-changed` paths is
/// missing. Without a working git the list is empty.
fn git_head_paths() -> Vec<PathBuf> {
    let mut names = vec![
        "HEAD".to_string(),
        "packed-refs".to_string(),
        "logs/HEAD".to_string(),
    ];
    // A detached HEAD names no branch; HEAD itself then holds the commit.
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        names.push(branch);
    }

    // `--git-path` answers relative to the working directory, which cargo
    // sets to the manifest directory; an absolute answer stays as it is.
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    names
        .iter()
        .filter_map(|name| git(&["rev-parse", "--git-path", name]))
        .map(|path| manifest_dir.join(path))
        .filter(|path| path.exists())
        .collect()
}
