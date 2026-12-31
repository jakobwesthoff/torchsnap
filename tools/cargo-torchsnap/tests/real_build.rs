// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One bundle with the real cargo: a gadget outside the repository that
//! depends on the repository's SDK by path, built for `wasm32-wasip2`
//! and packed.
//!
//! It needs the `wasm32-wasip2` target installed, as `just build-gadgets`
//! does.
//!
//! The build directory lies below `CARGO_TARGET_TMPDIR` and stays between
//! runs. With one of its own, every run would compile the SDK and its
//! dependencies, some 160 MiB with a cold compiler cache; only the first
//! run in a checkout does.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use cargo_torchsnap::inspect::api_of_wit;
use cargo_torchsnap::{Options, bundle};
use common::{MANIFEST, Sandbox, member_bytes, write};
use torchsnap_gadget_manifest::api::GADGET_PACKAGE_API;

fn repository_sdk() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../gadgets/gadget-sdk")
}

fn shell_quoted(path: &str) -> String {
    format!("'{}'", path.replace('\'', r"'\''"))
}

/// A `cargo` at `<root>/cargo` that keeps its intermediate artifacts below
/// `CARGO_TARGET_TMPDIR`.
///
/// Cargo may be configured to keep them in a directory per workspace path
/// (`build.build-dir`), and the sandbox is a new workspace on every run.
/// The environment variable outranks every configuration file. A test
/// cannot set it for its own process without `unsafe`, so a script sets it
/// for this cargo alone.
fn cargo_with_lasting_build_dir(root: &Path) -> PathBuf {
    let script = root.join("cargo");
    write(
        &script,
        format!(
            "#!/bin/sh\nCARGO_BUILD_BUILD_DIR={} exec {} \"$@\"\n",
            shell_quoted(concat!(env!("CARGO_TARGET_TMPDIR"), "/real_build")),
            shell_quoted(env!("CARGO")),
        ),
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("made executable");
    }
    script
}

#[test]
fn a_gadget_outside_the_repository_bundles_with_the_real_cargo() {
    let sdk = fs::canonicalize(repository_sdk()).expect("the SDK is in the repository");
    let sandbox = Sandbox::new();
    let dir = sandbox.root.join("demo");
    write(
        &dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"demo-gadget\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
             [lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\n\
             torchsnap-gadget-sdk = {{ path = \"{}\" }}\n\n[workspace]\n",
            sdk.display()
        ),
    );
    write(&dir.join("src/lib.rs"), "");
    write(&dir.join("manifest.toml"), MANIFEST);

    let options = Options {
        cargo: cargo_with_lasting_build_dir(&sandbox.root).into(),
    };
    let bundled = bundle(&dir, &options).expect("the gadget bundles");

    let wit = fs::read_to_string(sdk.join("wit/torchsnap-gadget.wit")).expect("the WIT file");
    let declared = api_of_wit(&wit, &sdk.join("wit/torchsnap-gadget.wit")).expect("a package line");
    assert_eq!(bundled.api, declared);
    assert_eq!(bundled.api, GADGET_PACKAGE_API.track());

    let component = fs::read(&bundled.wasm).expect("the component was copied");
    assert_eq!(&component[..4], b"\0asm", "a WebAssembly binary");
    assert_eq!(
        member_bytes(&bundled.archive, "demo_gadget.wasm"),
        component
    );
    let manifest = fs::read_to_string(dir.join("manifest.toml")).expect("manifest read");
    assert!(
        manifest.contains(&format!("api = \"{declared}\"")),
        "{manifest}"
    );
}
