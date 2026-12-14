// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Temporary gadget projects for the tests: a fake SDK whose WIT file
//! names an API, gadget directories that depend on it by path, and a
//! stand-in for `cargo` that reports a component without compiling one.

#![allow(dead_code, reason = "each test file uses part of the helpers")]

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use torchsnap_gadget_manifest::api::GADGET_PACKAGE_API;
use torchsnap_gadget_tool::Options;

pub const MANIFEST: &str = "\
[gadget]
id = \"demo\"
name = \"Demo\"
description = \"A gadget for the tool's tests\"
version = \"0.1.0\"
wasm = \"demo_gadget.wasm\"
icon = \"heroicons:hand-raised\"

[permissions]
clipboard = true
";

/// [`MANIFEST`] as `build` leaves it: with the `api` it stamped. `pack`
/// and `bundle_built` do not stamp, so they need a manifest that has it.
pub fn stamped_manifest() -> String {
    MANIFEST.replacen(
        "\n\n[permissions]",
        &format!(
            "\napi = \"{}\"\n\n[permissions]",
            GADGET_PACKAGE_API.track()
        ),
        1,
    )
}

/// A temporary directory with the canonical path cargo reports back.
pub struct Sandbox {
    _tmp: TempDir,
    pub root: PathBuf,
}

impl Sandbox {
    pub fn new() -> Self {
        let tmp = TempDir::new().expect("a temporary directory");
        let root = fs::canonicalize(tmp.path()).expect("the temporary directory exists");
        Self { _tmp: tmp, root }
    }
}

pub fn write(path: &Path, contents: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().expect("a file has a parent")).expect("parent created");
    fs::write(path, contents).expect("file written");
}

/// A crate named `torchsnap-gadget-sdk` at `<root>/sdk` whose WIT package
/// is `torchsnap:gadget@<version>`.
pub fn fake_sdk(root: &Path, version: &str) -> PathBuf {
    let sdk = root.join("sdk");
    write(
        &sdk.join("Cargo.toml"),
        "[package]\nname = \"torchsnap-gadget-sdk\"\nversion = \"0.0.1\"\nedition = \"2024\"\n",
    );
    write(&sdk.join("src/lib.rs"), "");
    write(
        &sdk.join("wit/torchsnap-gadget.wit"),
        format!("/// docs\npackage torchsnap:gadget@{version};\n\ninterface x {{}}\n"),
    );
    sdk
}

/// A cdylib crate `demo-gadget` at `<root>/<name>` that depends on the SDK
/// at `sdk`, with `manifest` as its manifest.toml and `[workspace]` of its
/// own so cargo does not look for a parent.
pub fn gadget(root: &Path, name: &str, sdk: &Path, manifest: &str) -> PathBuf {
    let dir = root.join(name);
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
    write(&dir.join("manifest.toml"), manifest);
    dir
}

/// What a stand-in `cargo` does for `cargo build`.
pub enum Build<'a> {
    /// Writes `artifact` and reports it as the component of the gadget at
    /// `gadget_dir`, like `--message-format json-render-diagnostics`.
    Reports {
        gadget_dir: &'a Path,
        artifact: &'a Path,
    },
    /// Reports `artifact` without writing it.
    Lies {
        gadget_dir: &'a Path,
        artifact: &'a Path,
    },
    /// Succeeds and reports nothing.
    Silent,
    /// Exits with this status.
    Fails(i32),
}

/// A `cargo` at `<root>/stub/cargo`. `cargo metadata` goes to the real
/// cargo, so the tool resolves real packages; every other call is
/// recorded (working directory, then arguments) and answered as `build`
/// says.
///
/// The real cargo runs without a rustc wrapper. Its answer does not depend
/// on one, and a wrapper such as kache would serve each of the rustc
/// probes cargo makes in the fresh sandbox, about 0.1 s per call.
pub fn stub_cargo(root: &Path, build: Build<'_>) -> PathBuf {
    let calls = root.join("stub/calls.txt");
    let mut script = format!(
        "#!/bin/sh\nif [ \"$1\" = metadata ]; then RUSTC_WRAPPER= exec '{real}' \"$@\"; fi\n\
         mkdir -p '{dir}'\n{{ pwd; printf '%s\\n' \"$@\"; echo; }} >> '{calls}'\n",
        real = env!("CARGO"),
        dir = calls.parent().expect("has a parent").display(),
        calls = calls.display(),
    );
    match build {
        Build::Reports {
            gadget_dir,
            artifact,
        } => script.push_str(&format!(
            "mkdir -p '{parent}'\nprintf 'wasm-bytes' > '{artifact}'\necho '{json}'\n",
            parent = artifact.parent().expect("has a parent").display(),
            artifact = artifact.display(),
            json = artifact_message(gadget_dir, artifact),
        )),
        Build::Lies {
            gadget_dir,
            artifact,
        } => {
            script.push_str(&format!(
                "echo '{}'\n",
                artifact_message(gadget_dir, artifact)
            ));
        }
        Build::Silent => {}
        Build::Fails(code) => script.push_str(&format!("exit {code}\n")),
    }
    let path = root.join("stub/cargo");
    write(&path, script);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("made executable");
    }
    path
}

/// The `compiler-artifact` line cargo prints for a finished cdylib.
pub fn artifact_message(gadget_dir: &Path, artifact: &Path) -> String {
    let manifest = gadget_dir.join("Cargo.toml");
    format!(
        "{{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file://{dir}#demo-gadget@0.1.0\",\
         \"manifest_path\":\"{manifest}\",\"target\":{{\"kind\":[\"cdylib\"],\
         \"crate_types\":[\"cdylib\"],\"name\":\"demo_gadget\",\"src_path\":\"{dir}/src/lib.rs\",\
         \"edition\":\"2024\",\"doc\":true,\"doctest\":false,\"test\":true}},\
         \"profile\":{{\"opt_level\":\"3\",\"debuginfo\":0,\"debug_assertions\":false,\
         \"overflow_checks\":false,\"test\":false}},\"features\":[],\
         \"filenames\":[\"{artifact}\"],\"executable\":null,\"fresh\":false}}",
        dir = gadget_dir.display(),
        manifest = manifest.display(),
        artifact = artifact.display(),
    )
}

/// The calls the stub recorded, each the working directory followed by
/// the arguments.
pub fn recorded_calls(root: &Path) -> Vec<Vec<String>> {
    let Ok(text) = fs::read_to_string(root.join("stub/calls.txt")) else {
        return Vec::new();
    };
    text.split("\n\n")
        .filter(|call| !call.is_empty())
        .map(|call| call.lines().map(str::to_owned).collect())
        .collect()
}

/// The member names of an archive, in archive order.
pub fn members(archive: &Path) -> Vec<String> {
    let file = fs::File::open(archive).expect("the archive exists");
    let mut zip = zip::ZipArchive::new(file).expect("a zip archive");
    (0..zip.len())
        .map(|index| {
            zip.by_index(index)
                .expect("a member")
                .name()
                .expect("a member name")
                .into_owned()
        })
        .collect()
}

/// The bytes of one member.
pub fn member_bytes(archive: &Path, name: &str) -> Vec<u8> {
    let file = fs::File::open(archive).expect("the archive exists");
    let mut zip = zip::ZipArchive::new(file).expect("a zip archive");
    let mut member = zip.by_name(name).expect("the member exists");
    let mut bytes = Vec::new();
    member.read_to_end(&mut bytes).expect("the member reads");
    bytes
}

/// A gadget project in a sandbox of its own: the fake SDK, the gadget
/// directory `demo` and the path where the stand-in cargo writes the
/// component.
pub struct Project {
    pub sandbox: Sandbox,
    pub dir: PathBuf,
    pub artifact: PathBuf,
}

impl Project {
    pub fn new(sdk_version: &str, manifest: &str) -> Self {
        let sandbox = Sandbox::new();
        let sdk = fake_sdk(&sandbox.root, sdk_version);
        let dir = gadget(&sandbox.root, "demo", &sdk, manifest);
        let artifact = dir.join("target/wasm32-wasip2/release/demo_gadget.wasm");
        Self {
            sandbox,
            dir,
            artifact,
        }
    }

    /// A project whose SDK declares the API of this tool's host.
    pub fn current(manifest: &str) -> Self {
        Self::new(&format!("{}.0", GADGET_PACKAGE_API.track()), manifest)
    }

    /// A project that is built already: the stamped manifest and the
    /// component in place, so it packs without cargo.
    pub fn built(manifest: &str) -> Self {
        let project = Self::current(manifest);
        write(&project.dir.join("demo_gadget.wasm"), b"\0asm");
        project
    }

    /// Options whose cargo builds the component as the real one reports
    /// it.
    pub fn options(&self) -> Options {
        self.options_with(Build::Reports {
            gadget_dir: &self.dir,
            artifact: &self.artifact,
        })
    }

    pub fn options_with(&self, build: Build<'_>) -> Options {
        Options {
            cargo: stub_cargo(&self.sandbox.root, build).into(),
        }
    }

    pub fn manifest(&self) -> String {
        fs::read_to_string(self.dir.join("manifest.toml")).expect("manifest read")
    }

    pub fn archive(&self) -> PathBuf {
        self.sandbox.root.join("demo.torchsnap")
    }
}

/// The host's gadget API with its minor moved by `offset`, as the version
/// of a fake SDK.
pub fn host_api_with_minor(offset: i64) -> String {
    let minor = i64::from(GADGET_PACKAGE_API.minor) + offset;
    format!("{}.{minor}.0", GADGET_PACKAGE_API.major)
}
