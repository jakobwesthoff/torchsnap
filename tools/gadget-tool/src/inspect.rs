// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget API the SDK of a gadget declares.
//!
//! It comes from `cargo metadata`, so a gadget outside this repository
//! gets the API of the SDK it really builds with, whether that SDK is a
//! path, a git checkout or a registry copy.

use std::ffi::OsStr;
use std::path::Path;

use cargo_metadata::{MetadataCommand, Package, PackageId};

use crate::error::Error;

/// The cargo package name of the SDK whose WIT package names the API.
pub const SDK_PACKAGE: &str = "torchsnap-gadget-sdk";

/// The WASI target a gadget is built for.
pub const GADGET_TARGET: &str = "wasm32-wasip2";

/// `major.minor` of the `torchsnap:gadget` package line in the text of a
/// WIT file read from `path`.
pub fn api_of_wit(text: &str, path: &Path) -> Result<String, Error> {
    text.lines()
        .find_map(|line| line.trim_start().strip_prefix("package torchsnap:gadget@"))
        .and_then(major_and_minor)
        .ok_or_else(|| Error::NoPackageLine {
            path: path.to_owned(),
        })
}

/// `major.minor` of a version that starts `<major>.<minor>.`.
fn major_and_minor(version: &str) -> Option<String> {
    let (major, rest) = leading_digits(version)?;
    let (minor, _) = leading_digits(rest.strip_prefix('.')?)?;
    Some(format!("{major}.{minor}"))
}

fn leading_digits(text: &str) -> Option<(&str, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    (end > 0).then(|| text.split_at(end))
}

/// `major.minor` of the WIT package of the SDK that the gadget at
/// `cargo_toml` resolves. `cargo` answers the metadata query from the
/// gadget's directory, so its `.cargo/config.toml` applies as in a build.
pub fn sdk_api(cargo: &OsStr, cargo_toml: &Path) -> Result<String, Error> {
    let metadata = MetadataCommand::new()
        .cargo_path(cargo)
        .manifest_path(cargo_toml)
        .current_dir(cargo_toml.parent().unwrap_or(Path::new(".")))
        .other_options(vec![
            "--filter-platform".to_owned(),
            GADGET_TARGET.to_owned(),
        ])
        .exec()
        .map_err(|source| Error::Metadata {
            manifest: cargo_toml.to_owned(),
            source,
        })?;
    let gadget = metadata
        .packages
        .iter()
        .find(|package| package.manifest_path == cargo_toml)
        .ok_or_else(|| Error::PackageMissing {
            manifest: cargo_toml.to_owned(),
        })?;
    let sdk = resolved_sdk(&metadata, &gadget.id).ok_or(Error::NoSdk)?;
    let wit = sdk
        .manifest_path
        .parent()
        .unwrap_or(&sdk.manifest_path)
        .join("wit/torchsnap-gadget.wit")
        .into_std_path_buf();
    let text = std::fs::read_to_string(&wit).map_err(|source| Error::Read {
        path: wit.clone(),
        source,
    })?;
    api_of_wit(&text, &wit)
}

/// The package named [`SDK_PACKAGE`] among the dependencies cargo resolved
/// for `gadget`. The resolve graph names packages, not dependency keys,
/// so a dependency renamed in `Cargo.toml` is found as well.
fn resolved_sdk<'a>(
    metadata: &'a cargo_metadata::Metadata,
    gadget: &PackageId,
) -> Option<&'a Package> {
    let node = metadata
        .resolve
        .as_ref()?
        .nodes
        .iter()
        .find(|node| &node.id == gadget)?;
    node.dependencies
        .iter()
        .filter_map(|id| metadata.packages.iter().find(|package| &package.id == id))
        .find(|package| package.name.as_str() == SDK_PACKAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(text: &str) -> Result<String, Error> {
        api_of_wit(text, Path::new("torchsnap-gadget.wit"))
    }

    #[test]
    fn the_api_is_major_and_minor_of_the_gadget_package() {
        let wit = "/// docs\npackage torchsnap:gadget@0.3.0;\n\ninterface x {}\n";
        assert_eq!(api(wit).expect("parses"), "0.3");
    }

    #[test]
    fn it_follows_the_package_version_of_the_wit_file() {
        assert_eq!(
            api("package torchsnap:gadget@1.12.4;\n").expect("parses"),
            "1.12"
        );
    }

    #[test]
    fn a_pre_release_suffix_does_not_reach_the_api() {
        assert_eq!(
            api("package torchsnap:gadget@0.11.0-rc.1;\n").expect("parses"),
            "0.11"
        );
    }

    #[test]
    fn a_wit_file_without_a_package_line_is_refused() {
        let error = api("interface x {}\n").expect_err("no package line");
        assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
        assert!(
            error.to_string().contains("torchsnap-gadget.wit"),
            "{error}"
        );
    }

    #[test]
    fn the_host_package_is_not_the_gadget_package() {
        let error = api("package torchsnap:host@0.3.0;\n").expect_err("wrong package");
        assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
    }

    #[test]
    fn a_package_line_inside_a_comment_does_not_count() {
        let error = api("// package torchsnap:gadget@9.9.0;\n").expect_err("only a comment");
        assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
    }

    #[test]
    fn a_version_without_a_minor_is_refused() {
        let error = api("package torchsnap:gadget@1;\n").expect_err("no minor");
        assert!(matches!(error, Error::NoPackageLine { .. }), "{error}");
    }
}
