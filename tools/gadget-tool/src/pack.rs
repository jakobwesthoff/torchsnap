// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Packs a gadget directory into the `.torchsnap` archive the host
//! installs.
//!
//! Every file under the directory goes in except build inputs and
//! developer-only files, so a new manifest feature that points at another
//! file (migrations, assets, fixture data) works without a change here and
//! the archive cannot silently lack a file the loader expects.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::error::Error;

/// What the root of a gadget directory holds only to build it: the cargo
/// project, its output and version control. The same names deeper down
/// are content.
const BUILD_INPUTS: [&str; 6] = [
    "target",
    "Cargo.toml",
    "Cargo.lock",
    "src",
    ".gitignore",
    ".git",
];

/// One file or directory that goes into the archive.
struct Member {
    /// The name in the archive, `/`-separated, a directory with a
    /// trailing `/`.
    name: String,
    path: PathBuf,
    is_dir: bool,
}

/// The members of the archive written for `dir`, in archive order.
/// Directories end in `/`.
///
/// The archive is written beside its final path and renamed into place,
/// so a failed pack leaves neither a half-written archive nor the stale
/// one's content under a new name. Members are sorted and carry fixed
/// timestamps, so the same files pack to the same bytes.
pub fn pack(dir: &Path, archive: &Path) -> Result<Vec<String>, Error> {
    let mut members = Vec::new();
    collect(dir, "", &mut members)?;
    members.sort_by(|a, b| a.name.cmp(&b.name));

    let mut partial = archive.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    if let Err(error) = write_archive(&partial, &members) {
        // The failure is the news; a leftover that cannot be removed adds
        // nothing to it.
        fs::remove_file(&partial).ok();
        return Err(error);
    }
    fs::rename(&partial, archive).map_err(|source| Error::Write {
        path: archive.to_owned(),
        source,
    })?;
    Ok(members.into_iter().map(|member| member.name).collect())
}

/// Whether the entry at `relative` (a `/`-separated path under the
/// gadget directory) stays out of the archive.
pub fn is_excluded(relative: &str) -> bool {
    let first = relative.split('/').next().unwrap_or(relative);
    BUILD_INPUTS.contains(&first) || relative.ends_with(".torchsnap")
}

/// Adds everything below `dir`, `prefix` being the archive path of `dir`.
/// Symlinks are followed, so a linked file is stored as its content.
fn collect(dir: &Path, prefix: &str, members: &mut Vec<Member>) -> Result<(), Error> {
    let read = |source| Error::Read {
        path: dir.to_owned(),
        source,
    };
    for entry in fs::read_dir(dir).map_err(read)? {
        let entry = entry.map_err(read)?;
        let relative = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if is_excluded(&relative) {
            continue;
        }
        let path = entry.path();
        let metadata = fs::metadata(&path).map_err(|source| Error::Read {
            path: path.clone(),
            source,
        })?;
        if metadata.is_dir() {
            let name = format!("{relative}/");
            collect(&path, &name, members)?;
            members.push(Member {
                name,
                path,
                is_dir: true,
            });
        } else if metadata.is_file() {
            members.push(Member {
                name: relative,
                path,
                is_dir: false,
            });
        }
    }
    Ok(())
}

fn write_archive(path: &Path, members: &[Member]) -> Result<(), Error> {
    let write_error = |source| Error::Write {
        path: path.to_owned(),
        source,
    };
    let pack_error = |source| Error::Pack {
        path: path.to_owned(),
        source,
    };
    let mut zip = ZipWriter::new(File::create(path).map_err(write_error)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for member in members {
        if member.is_dir {
            zip.add_directory(&member.name, options.unix_permissions(0o755))
                .map_err(pack_error)?;
            continue;
        }
        let mode = if is_executable(&member.path) {
            0o755
        } else {
            0o644
        };
        zip.start_file(&member.name, options.unix_permissions(mode))
            .map_err(pack_error)?;
        let mut file = File::open(&member.path).map_err(|source| Error::Read {
            path: member.path.clone(),
            source,
        })?;
        io::copy(&mut file, &mut zip).map_err(write_error)?;
    }
    zip.finish().map_err(pack_error)?;
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_inputs_at_the_root_are_excluded() {
        for path in [
            "target",
            "target/debug/x",
            "Cargo.toml",
            "Cargo.lock",
            "src",
            "src/lib.rs",
            ".gitignore",
            ".git",
            ".git/HEAD",
        ] {
            assert!(is_excluded(path), "{path}");
        }
    }

    #[test]
    fn the_same_names_deeper_down_are_content() {
        for path in [
            "assets/src/x.txt",
            "assets/target",
            "vendor/Cargo.toml",
            "docs/.gitignore",
            "sub/.git",
        ] {
            assert!(!is_excluded(path), "{path}");
        }
    }

    #[test]
    fn a_stale_archive_is_excluded_at_any_depth() {
        for path in ["old.torchsnap", "nested/old.torchsnap"] {
            assert!(is_excluded(path), "{path}");
        }
    }

    #[test]
    fn manifest_wasm_and_assets_are_included() {
        for path in [
            "manifest.toml",
            "gadget.wasm",
            "assets",
            "assets/bang.json",
            "migrations/001_init.sql",
            "README.md",
            "targets.txt",
            "src-notes.md",
            "Cargo.toml.orig",
        ] {
            assert!(!is_excluded(path), "{path}");
        }
    }
}
