// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `cargo torchsnap build` builds a gadget, stamps its manifest and checks
//! the manifest the way the host does. `cargo torchsnap bundle` does the
//! same and packs the `.torchsnap` archive the host installs.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use torchsnap_gadget_manifest::Manifest;

pub mod cargo;
pub mod error;
pub mod inspect;
pub mod pack;
pub mod stamp;

pub use error::Error;

/// How the build runs cargo.
#[derive(Debug, Clone)]
pub struct Options {
    /// The cargo executable. Cargo exports its own path as `CARGO` to the
    /// subcommands it starts, so the build uses the same toolchain.
    pub cargo: OsString,
}

impl Options {
    pub fn from_environment() -> Self {
        Self {
            cargo: std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()),
        }
    }
}

/// What a build produced.
#[derive(Debug)]
pub struct Built {
    /// The gadget API the manifest declares after the build.
    pub api: String,
    /// The component, at the path the manifest's `wasm` names.
    pub wasm: PathBuf,
    /// What the host would warn about in the gadget's console.
    pub warnings: Vec<String>,
}

/// What a bundle produced.
#[derive(Debug)]
pub struct Bundled {
    /// `<dir>.torchsnap`, next to the gadget directory.
    pub archive: PathBuf,
    /// The gadget API the packed manifest declares.
    pub api: String,
    /// The component, at the path the manifest's `wasm` names.
    pub wasm: PathBuf,
    /// The archive's members, directories ending in `/`.
    pub members: Vec<String>,
    /// What the host would warn about in the gadget's console.
    pub warnings: Vec<String>,
}

/// Builds the gadget in `dir` and stamps its manifest.
///
/// The manifest is stamped and checked before cargo runs, and the stamped
/// manifest is written only after the build succeeded, so a refused
/// manifest or a failed build leaves the directory as it was.
pub fn build(dir: &Path, options: &Options) -> Result<Built, Error> {
    let dir = canonical(dir)?;
    let manifest_path = dir.join("manifest.toml");
    let cargo_toml = dir.join("Cargo.toml");
    for (file, path) in [
        ("manifest.toml", &manifest_path),
        ("Cargo.toml", &cargo_toml),
    ] {
        if !path.is_file() {
            return Err(Error::NotAGadgetDirectory { dir, file });
        }
    }
    let original = fs::read_to_string(&manifest_path).map_err(|source| Error::Read {
        path: manifest_path.clone(),
        source,
    })?;

    let api = inspect::sdk_api(&options.cargo, &cargo_toml)?;
    let stamped = stamp::stamp_manifest(&original, &api)?;

    // The host's own rules, so what it would refuse at install or enable
    // stops here. `parse` reads only the header of a gadget for another
    // API, which `check_gadget_api` then refuses by name.
    let manifest = Manifest::parse(&stamped).map_err(Error::Manifest)?;
    manifest.check_gadget_api().map_err(Error::ApiMismatch)?;
    let mut warnings = manifest.unknown_key_warnings();
    warnings.extend(manifest.max_size_warning());

    let component = cargo::compile(&options.cargo, &cargo_toml)?;
    if !component.is_file() {
        return Err(Error::ArtifactMissing { path: component });
    }
    let wasm = dir.join(&manifest.gadget.wasm);
    let write_error = |source| Error::Write {
        path: wasm.clone(),
        source,
    };
    if let Some(parent) = wasm.parent() {
        fs::create_dir_all(parent).map_err(write_error)?;
    }
    fs::copy(&component, &wasm).map_err(write_error)?;
    if stamped != original {
        fs::write(&manifest_path, &stamped).map_err(|source| Error::Write {
            path: manifest_path.clone(),
            source,
        })?;
    }

    Ok(Built {
        api,
        wasm,
        warnings,
    })
}

/// Builds the gadget in `dir` as [`build`] does and packs it into
/// `<dir>.torchsnap`. A refusal or a failed build writes no archive.
pub fn bundle(dir: &Path, options: &Options) -> Result<Bundled, Error> {
    let built = build(dir, options)?;
    let (archive, members) = pack_directory(&canonical(dir)?)?;
    Ok(Bundled {
        archive,
        api: built.api,
        wasm: built.wasm,
        members,
        warnings: built.warnings,
    })
}

/// Packs the already built gadget in `dir` into `<dir>.torchsnap`: the
/// manifest is checked as [`build`] checks it and the component must be at
/// the path it names. Cargo does not run and the manifest is not changed.
pub fn bundle_built(dir: &Path) -> Result<Bundled, Error> {
    let dir = canonical(dir)?;
    let manifest_path = dir.join("manifest.toml");
    let text = fs::read_to_string(&manifest_path).map_err(|source| Error::Read {
        path: manifest_path.clone(),
        source,
    })?;
    let manifest = Manifest::parse(&text).map_err(Error::Manifest)?;
    manifest.check_gadget_api().map_err(Error::ApiMismatch)?;
    let wasm = dir.join(&manifest.gadget.wasm);
    if !wasm.is_file() {
        return Err(Error::NoComponent { path: wasm });
    }
    let mut warnings = manifest.unknown_key_warnings();
    warnings.extend(manifest.max_size_warning());
    let (archive, members) = pack_directory(&dir)?;
    Ok(Bundled {
        archive,
        api: manifest.gadget.api,
        wasm,
        members,
        warnings,
    })
}

/// `dir` resolved, so the archive lands beside the directory however the
/// path was spelled (`demo/`, `.`, a symlink).
fn canonical(dir: &Path) -> Result<PathBuf, Error> {
    fs::canonicalize(dir).map_err(|source| Error::Read {
        path: dir.to_owned(),
        source,
    })
}

/// Packs `dir` into `<dir>.torchsnap` beside it.
fn pack_directory(dir: &Path) -> Result<(PathBuf, Vec<String>), Error> {
    let name = dir.file_name().ok_or_else(|| Error::NotAGadgetDirectory {
        dir: dir.to_owned(),
        file: "manifest.toml",
    })?;
    let mut archive_name = name.to_owned();
    archive_name.push(".torchsnap");
    let archive = dir.with_file_name(archive_name);
    let members = pack::pack(dir, &archive)?;
    Ok((archive, members))
}
