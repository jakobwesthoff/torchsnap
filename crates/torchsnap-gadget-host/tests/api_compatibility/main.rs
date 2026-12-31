// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checks the gadget API against the copy of its last release.
//!
//! The gadget API is the WIT contract between the host and the gadgets
//! built for it. A gadget built against one release has to keep loading
//! until the API declares a new major version, so a change that breaks it
//! is either refused here or accepted on purpose, one reviewed line at a
//! time. The rules are in [`wit`].

mod breaks;
mod lint;
mod manifest;
mod wit;

use std::path::{Path, PathBuf};

use serde_json::Value;
use wit_parser::Resolve;

/// One way the live contract differs from the released one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The rule that reports it, such as `R3`.
    pub rule: String,
    /// The item it is about, as `/`-separated segments.
    pub path: String,
    /// What changed, in words for the author who has to decide.
    pub text: String,
}

impl Finding {
    pub fn new(rule: &str, path: String, text: String) -> Self {
        Self {
            rule: rule.to_owned(),
            path,
            text,
        }
    }

    /// The stable name of the finding, which an accepted break quotes.
    pub fn id(&self) -> String {
        format!("{} {}", self.rule, self.path)
    }
}

// =========================================================
// The contract on disk
// =========================================================

/// Where the pieces of one side of the contract are.
struct Contract {
    wit: PathBuf,
    schema: PathBuf,
}

impl Contract {
    /// The live contract of the repository.
    fn live() -> Self {
        let gadgets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gadgets");
        Self {
            wit: gadgets.join("gadget-sdk/wit"),
            schema: gadgets.join("gadget-manifest/manifest-schema.json"),
        }
    }

    /// A released copy: `wit/` and `manifest-schema.json` below `dir`.
    fn released(dir: &Path) -> Self {
        Self {
            wit: dir.join("wit"),
            schema: dir.join("manifest-schema.json"),
        }
    }

    fn resolve(&self) -> Result<Resolve, String> {
        let mut resolve = Resolve::default();
        resolve
            .push_dir(&self.wit)
            .map_err(|error| format!("read the WIT of {}: {error:#}", self.wit.display()))?;
        Ok(resolve)
    }

    fn json(path: &Path) -> Result<Value, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
    }
}

/// The files a released copy has to hold. A copy missing one cannot say
/// what was released, so the check refuses it instead of comparing with
/// nothing.
fn missing_from(released: &Path) -> Vec<String> {
    ["wit", "manifest-schema.json", "manifests"]
        .into_iter()
        .filter(|name| !released.join(name).exists())
        .map(|name| {
            format!(
                "released copy incomplete: {} has no `{name}`",
                released.display()
            )
        })
        .collect()
}

/// The version of the gadget package of a contract, such as `0.10.0`.
fn version_of(resolve: &Resolve) -> Option<String> {
    resolve.packages.iter().find_map(|(_, package)| {
        let name = &package.name;
        (name.namespace == "torchsnap" && name.name == "gadget")
            .then(|| name.version.as_ref().map(ToString::to_string))
            .flatten()
    })
}

/// The versions of the gadget package on both sides, such as `0.10.0`
/// released and `0.17.0` live.
#[derive(Debug)]
struct Versions {
    released: String,
    live: String,
}

/// Everything the live contract changed against the released copy in
/// `released_dir`, before the list of accepted breaks is applied. The
/// error is a reason the comparison cannot be made.
fn findings(released_dir: &Path, live: &Contract) -> Result<(Versions, Vec<Finding>), String> {
    let missing = missing_from(released_dir);
    if !missing.is_empty() {
        return Err(missing.join("\n"));
    }
    let released = Contract::released(released_dir);
    let (released_wit, live_wit) = (released.resolve()?, live.resolve()?);
    let (released_schema, live_schema) = (
        Contract::json(&released.schema)?,
        Contract::json(&live.schema)?,
    );

    // A change of the manifest schema needs the same version bump as one
    // of the WIT.
    let other_changes = released_schema != live_schema;
    let mut found = wit::compare(&released_wit, &live_wit, other_changes);
    found.extend(manifest::compare(&released_schema, &live_schema));
    found.extend(manifest::corpus_findings(&released_dir.join("manifests")));
    let versions = Versions {
        released: version_of(&released_wit)
            .ok_or("the released WIT has no gadget package version")?,
        live: version_of(&live_wit).ok_or("the live WIT has no gadget package version")?,
    };
    Ok((versions, found))
}

/// What is wrong with the live contract: the findings no accepted break
/// covers and the entries that may not stand.
fn problems(released_dir: &Path, live: &Contract, breaks_file: &Path) -> Vec<String> {
    let (versions, found) = match findings(released_dir, live) {
        Ok(result) => result,
        Err(reason) => return vec![reason],
    };
    let text = match std::fs::read_to_string(breaks_file) {
        Ok(text) => text,
        Err(error) => return vec![format!("read {}: {error}", breaks_file.display())],
    };
    match breaks::parse(&text) {
        Ok(entries) => breaks::apply(&versions.released, &versions.live, &entries, &found),
        Err(error) => vec![format!("{}: {error}", breaks_file.display())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The seed and its list live in the repository.
    fn repository_copy() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gadgets/released-api")
    }

    /// The released copy the check reads: the one the release guard names,
    /// else the one in the repository.
    fn released_copy() -> PathBuf {
        std::env::var_os("TORCHSNAP_RELEASED_API").map_or_else(repository_copy, PathBuf::from)
    }

    /// Every error variant of the host package has an `other(string)` case,
    /// so a host that learns a new way to fail has a case to put it in.
    #[test]
    fn every_capability_error_variant_has_an_other_case() {
        let resolve = Contract::live().resolve().expect("the live WIT parses");
        let missing = lint::error_variants_without_other(&resolve);
        assert!(missing.is_empty(), "no `other(string)` case: {missing:#?}");
    }

    #[test]
    fn the_contract_is_compatible_with_the_released_copy() {
        let problems = problems(
            &released_copy(),
            &Contract::live(),
            &repository_copy().join("accepted-breaks.toml"),
        );
        assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    }

    fn ids(found: &[Finding]) -> Vec<String> {
        let mut ids: Vec<String> = found.iter().map(Finding::id).collect();
        ids.sort();
        ids
    }

    /// A copy of the live manifest schema and corpus in a scratch
    /// directory, ready to take a `wit/` of its own.
    fn scratch_copy_of_the_live_contract() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let live = Contract::live();
        std::fs::copy(&live.schema, dir.path().join("manifest-schema.json")).expect("copy");
        copy_tree(
            &repository_copy().join("manifests"),
            &dir.path().join("manifests"),
        );
        dir
    }

    fn copy_tree(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).expect("mkdir");
        for entry in std::fs::read_dir(from).expect("a readable directory") {
            let entry = entry.expect("an entry");
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).expect("copy");
            }
        }
    }

    /// The two WIT files of the 0.9.0 release against the live contract:
    /// the change of 0.10 that was not an addition to an imported
    /// interface, and the changes of the exports since.
    #[test]
    fn the_live_contract_against_the_wit_of_0_9_0_reports_the_changes_since() {
        let dir = scratch_copy_of_the_live_contract();
        copy_tree(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/api_compatibility/fixtures/wit-0.9.0"),
            &dir.path().join("wit"),
        );
        let (_, found) = findings(dir.path(), &Contract::live()).expect("compares");
        // The corpus is the released copy's. Whether its manifests parse
        // with the live parser is the business of the M4 tests, and the
        // snapshot at a release replaces the corpus.
        let wit_only: Vec<String> = ids(&found)
            .into_iter()
            .filter(|id| !id.starts_with("M4 "))
            .collect();
        assert_eq!(
            wit_only,
            [
                "R1 torchsnap:gadget/search",
                "R1 torchsnap:host/command-types",
                "R1 torchsnap:host/http-types",
                "R2 torchsnap:gadget/catalog/publish",
                "R2 torchsnap:gadget/gadget-events/describe",
                "R2 torchsnap:gadget/gadget-events/stats",
                "R2 torchsnap:gadget/gadget-events/update",
                "R2 torchsnap:host/clipboard/write-text",
                "R2 torchsnap:host/filesystem/file-exists",
                "R2 torchsnap:host/filesystem/read-file",
                "R2 torchsnap:host/frecency/top-items",
                "R2 torchsnap:host/logging/log",
                "R2 torchsnap:host/requests/start-command",
                "R2 torchsnap:host/requests/start-http",
                "R2 torchsnap:host/requests/start-metadata",
                "R2 torchsnap:host/requests/start-sleep",
                "R2 torchsnap:host/requests/take-command",
                "R2 torchsnap:host/requests/take-http",
                "R2 torchsnap:host/requests/take-metadata",
                "R2 torchsnap:host/sql-storage/[method]sql-handle.execute",
                "R2 torchsnap:host/sql-storage/[method]sql-handle.query",
                "R2 torchsnap:host/sql-storage/connection",
                "R3 torchsnap:gadget/gadget-events/gadget-event",
                "R3 torchsnap:gadget/gadget-events/gadget-info",
                "R3 torchsnap:gadget/gadget-events/gadget-update",
                "R3 torchsnap:gadget/gadget-events/prop",
                "R3 torchsnap:gadget/gadget-events/stat-row",
                "R3 torchsnap:gadget/tree/node",
                "R3 torchsnap:gadget/tree/prop",
                "R3 torchsnap:gadget/tree/tree",
                "R3 torchsnap:gadget/tree/value",
                "R3 torchsnap:gadget/ui-types/collection-state",
                "R3 torchsnap:gadget/ui-types/effect",
                "R3 torchsnap:gadget/ui-types/event",
                "R3 torchsnap:gadget/ui-types/extension",
                "R3 torchsnap:gadget/ui-types/host-state",
                "R3 torchsnap:gadget/ui-types/open-request",
                "R3 torchsnap:gadget/ui-types/prop",
                "R3 torchsnap:gadget/ui-types/subscription",
                "R3 torchsnap:gadget/ui-types/timer",
                "R3 torchsnap:gadget/ui-types/view-info",
                "R3 torchsnap:gadget/ui-types/view-request",
                "R3 torchsnap:gadget/ui-types/view-update",
                "R3 torchsnap:host/assets/assets-error",
                "R3 torchsnap:host/clipboard/clipboard-error",
                "R3 torchsnap:host/filesystem/file-metadata",
                "R3 torchsnap:host/filesystem/fs-error",
                "R3 torchsnap:host/frecency/frecency-item",
                "R3 torchsnap:host/logging/value",
                "R3 torchsnap:host/opener/opener-error",
                "R3 torchsnap:host/path-resolver/resolve-error",
                "R3 torchsnap:host/requests/command-error",
                "R3 torchsnap:host/requests/command-options",
                "R3 torchsnap:host/requests/command-result",
                "R3 torchsnap:host/requests/http-error",
                "R3 torchsnap:host/requests/http-request",
                "R3 torchsnap:host/requests/http-response",
                "R3 torchsnap:host/requests/lookup-result",
                "R3 torchsnap:host/requests/website-metadata-error",
                "R3 torchsnap:host/website-metadata/cache-entry",
                "R3 torchsnap:host/website-metadata/website-metadata-error",
                "R5 torchsnap:gadget/world/gadget/export/search",
                "R5 torchsnap:gadget/world/gadget/import/torchsnap:host:command-types",
                "R5 torchsnap:gadget/world/gadget/import/torchsnap:host:http-types",
            ]
        );
    }

    #[test]
    fn a_copy_without_the_manifest_schema_is_incomplete() {
        let dir = scratch_copy_of_the_live_contract();
        copy_tree(&Contract::live().wit, &dir.path().join("wit"));
        std::fs::remove_file(dir.path().join("manifest-schema.json")).expect("remove");
        let error = findings(dir.path(), &Contract::live()).expect_err("incomplete");
        assert!(
            error.contains("released copy incomplete") && error.contains("manifest-schema.json"),
            "{error}"
        );
    }

    /// The live contract as the released side and a copy with one error
    /// type changed, at the next minor, as the current side. It reads
    /// neither the environment nor the list of accepted breaks.
    #[test]
    fn a_changed_released_type_fails_the_check() {
        let live = Contract::live();
        let track = torchsnap_gadget_manifest::api::GADGET_PACKAGE_API;
        let (now, next) = (track.track(), track.newer_track());
        let mutated = tempfile::tempdir().expect("tempdir");
        for relative in ["torchsnap-gadget.wit", "deps/host/host.wit"] {
            let text = std::fs::read_to_string(live.wit.join(relative)).expect("reads");
            let text = text
                .replace(&format!("@{now}."), &format!("@{next}."))
                .replacen("invalid-url(string)", "invalid-url(u32)", 1);
            let target = mutated.path().join(relative);
            std::fs::create_dir_all(target.parent().expect("a parent")).expect("mkdir");
            std::fs::write(target, text).expect("writes");
        }
        let released = live.resolve().expect("the live WIT parses");
        let mut current = Resolve::default();
        current
            .push_dir(mutated.path())
            .expect("the mutated WIT parses");
        let found = wit::compare(&released, &current, false);
        assert_eq!(ids(&found), ["R3 torchsnap:host/opener/opener-error"]);
    }
}
