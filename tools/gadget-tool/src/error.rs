// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Why `cargo torchsnap build` stops. Each message is written for the
//! gadget's author and names the file or step it is about.

use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

use torchsnap_gadget_manifest::ManifestError;
use torchsnap_gadget_manifest::api::ApiMismatch;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot write {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{dir} has no {file}, so it is not a gadget directory")]
    NotAGadgetDirectory { dir: PathBuf, file: &'static str },
    #[error("manifest.toml is not valid TOML")]
    NotToml(#[source] toml_edit::TomlError),
    #[error("manifest.toml has no [gadget] table")]
    NoGadgetTable,
    #[error("cargo metadata failed for {manifest}")]
    Metadata {
        manifest: PathBuf,
        #[source]
        source: cargo_metadata::Error,
    },
    #[error("{manifest} is not a package of the cargo metadata it produced")]
    PackageMissing { manifest: PathBuf },
    #[error(
        "the gadget does not depend on `torchsnap-gadget-sdk`, so there is no gadget API to stamp"
    )]
    NoSdk,
    #[error("{path} has no `package torchsnap:gadget@<major>.<minor>.<patch>;` line")]
    NoPackageLine { path: PathBuf },
    #[error(
        "cargo built no component for the gadget: its `[lib]` needs `crate-type = [\"cdylib\"]`"
    )]
    NoCdylib,
    #[error("`cargo build` failed ({status})")]
    BuildFailed { status: ExitStatus },
    #[error("cannot run cargo ({program})")]
    CargoNotRun {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error("cannot read the output of cargo")]
    CargoOutput(#[source] io::Error),
    #[error("{path} does not exist: build the gadget with `cargo torchsnap build` first")]
    NoComponent { path: PathBuf },
    #[error("cargo reported success but built no {path}")]
    ArtifactMissing { path: PathBuf },
    #[error("Torchsnap would refuse manifest.toml")]
    Manifest(#[source] ManifestError),
    #[error("Torchsnap would refuse the gadget API of this build")]
    ApiMismatch(#[source] ApiMismatch),
    #[error("cannot pack {path}")]
    Pack {
        path: PathBuf,
        #[source]
        source: zip::result::ZipError,
    },
}
