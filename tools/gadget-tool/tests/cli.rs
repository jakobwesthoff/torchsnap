// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `cargo-torchsnap` binary as cargo and a shell start it.

mod common;

use std::fs;
use std::process::{Command, Output};

use common::{Build, MANIFEST, Sandbox, fake_sdk, gadget, stamped_manifest, stub_cargo, write};
use torchsnap_gadget_manifest::api::GADGET_PACKAGE_API;

struct Run {
    sandbox: Sandbox,
    dir: std::path::PathBuf,
    cargo: std::path::PathBuf,
}

impl Run {
    fn new(sdk_version: &str, manifest: &str) -> Self {
        let sandbox = Sandbox::new();
        let sdk = fake_sdk(&sandbox.root, sdk_version);
        let dir = gadget(&sandbox.root, "demo", &sdk, manifest);
        let artifact = dir.join("target/wasm32-wasip2/release/demo_gadget.wasm");
        let cargo = stub_cargo(
            &sandbox.root,
            Build::Reports {
                gadget_dir: &dir,
                artifact: &artifact,
            },
        );
        Self {
            sandbox,
            dir,
            cargo,
        }
    }

    fn current() -> Self {
        Self::new(&format!("{}.0", GADGET_PACKAGE_API.track()), MANIFEST)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-torchsnap"));
        command.env("CARGO", &self.cargo);
        command
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn succeeded(output: &Output) {
    assert!(output.status.success(), "{}", text(&output.stderr));
}

#[test]
fn cargo_starts_it_with_the_subcommand_name_first() {
    let run = Run::current();
    let output = run
        .command()
        .args(["torchsnap", "build"])
        .arg(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(run.sandbox.root.join("demo.torchsnap").exists());
    let out = text(&output.stdout);
    assert!(out.contains("demo.torchsnap"), "{out}");
    assert!(out.contains(&GADGET_PACKAGE_API.track()), "{out}");
}

#[test]
fn a_shell_may_leave_the_subcommand_name_out() {
    let run = Run::current();
    let output = run
        .command()
        .arg("build")
        .arg(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(run.sandbox.root.join("demo.torchsnap").exists());
}

#[test]
fn without_a_directory_the_current_one_is_built() {
    let run = Run::current();
    let output = run
        .command()
        .args(["torchsnap", "build"])
        .current_dir(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(run.sandbox.root.join("demo.torchsnap").exists());
}

#[test]
fn a_refusal_prints_the_whole_chain_and_fails() {
    let run = Run::new(
        &format!("{}.0", GADGET_PACKAGE_API.track()),
        &MANIFEST.replace("0.1.0", "one"),
    );
    let output = run
        .command()
        .arg("build")
        .arg(&run.dir)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(1));
    let err = text(&output.stderr);
    assert!(
        err.starts_with("error: Torchsnap would refuse manifest.toml"),
        "{err}"
    );
    assert!(err.contains("gadget.version"), "{err}");
    assert!(!run.sandbox.root.join("demo.torchsnap").exists());
}

#[test]
fn warnings_go_to_the_error_stream_and_do_not_fail_the_build() {
    let manifest = MANIFEST.replace("wasm =", "colour = \"red\"\nwasm =");
    let run = Run::new(&format!("{}.0", GADGET_PACKAGE_API.track()), &manifest);
    let output = run
        .command()
        .arg("build")
        .arg(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    let err = text(&output.stderr);
    assert!(
        err.contains("warning: manifest.toml has the key `gadget.colour`"),
        "{err}"
    );
}

#[test]
fn help_names_the_build_command() {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-torchsnap"))
        .args(["torchsnap", "--help"])
        .output()
        .expect("runs");
    succeeded(&output);
    let out = text(&output.stdout);
    assert!(out.contains("build"), "{out}");
    assert!(out.contains("cargo torchsnap"), "{out}");
}

#[test]
fn the_manifest_is_left_stamped_for_the_next_run() {
    let run = Run::current();
    succeeded(
        &run.command()
            .arg("build")
            .arg(&run.dir)
            .output()
            .expect("runs"),
    );
    let manifest = fs::read_to_string(run.dir.join("manifest.toml")).expect("read");
    assert!(
        manifest.contains(&format!("api = \"{}\"", GADGET_PACKAGE_API.track())),
        "{manifest}"
    );
}

#[test]
fn pack_packs_a_built_gadget() {
    let run = Run::new(
        &format!("{}.0", GADGET_PACKAGE_API.track()),
        &stamped_manifest(),
    );
    write(&run.dir.join("demo_gadget.wasm"), b"\0asm");
    let output = run
        .command()
        .args(["torchsnap", "pack"])
        .arg(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(run.sandbox.root.join("demo.torchsnap").exists());
    assert!(text(&output.stdout).contains("demo.torchsnap"));
}

#[test]
fn pack_of_an_unbuilt_gadget_fails_with_the_way_out() {
    let run = Run::current();
    let output = run
        .command()
        .arg("pack")
        .arg(&run.dir)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(1));
    let err = text(&output.stderr);
    assert!(err.starts_with("error: "), "{err}");
    assert!(err.contains("cargo torchsnap build"), "{err}");
}
