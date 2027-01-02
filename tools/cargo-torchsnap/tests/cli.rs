// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `cargo-torchsnap` binary as cargo and a shell start it.

mod common;

use std::fs;
use std::process::{Command, Output};

use common::{
    Build, MANIFEST, Sandbox, fake_sdk, gadget, recorded_calls, stamped_manifest, stub_cargo, write,
};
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

    fn archive(&self) -> std::path::PathBuf {
        self.sandbox.root.join("demo.torchsnap")
    }

    fn component(&self) -> std::path::PathBuf {
        self.dir.join("demo_gadget.wasm")
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn succeeded(output: &Output) {
    assert!(output.status.success(), "{}", text(&output.stderr));
}

// =========================================================
// build
// =========================================================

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
    assert!(run.component().exists());
    let out = text(&output.stdout);
    assert!(out.contains("demo_gadget.wasm"), "{out}");
    assert!(out.contains(&GADGET_PACKAGE_API.track()), "{out}");
}

#[test]
fn build_writes_no_archive() {
    let run = Run::current();
    let output = run
        .command()
        .args(["torchsnap", "build"])
        .arg(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(!run.archive().exists());
    assert!(!text(&output.stdout).contains(".torchsnap"));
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
    assert!(run.component().exists());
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
    assert!(run.component().exists());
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
    assert!(!run.component().exists());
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
        err.contains("warning: Ignored the key `gadget.colour` of manifest.toml"),
        "{err}"
    );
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

// =========================================================
// bundle
// =========================================================

#[test]
fn bundle_builds_and_packs_the_gadget() {
    let run = Run::current();
    let output = run
        .command()
        .args(["torchsnap", "bundle"])
        .arg(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(run.component().exists());
    assert!(run.archive().exists());
    assert_eq!(recorded_calls(&run.sandbox.root).len(), 1);
    let out = text(&output.stdout);
    assert!(out.contains("demo.torchsnap"), "{out}");
    assert!(out.contains(&GADGET_PACKAGE_API.track()), "{out}");
}

#[test]
fn without_a_directory_the_current_one_is_bundled() {
    let run = Run::current();
    let output = run
        .command()
        .args(["torchsnap", "bundle"])
        .current_dir(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(run.archive().exists());
}

#[test]
fn a_refused_bundle_fails_without_an_archive() {
    let run = Run::new(
        &format!("{}.0", GADGET_PACKAGE_API.track()),
        &MANIFEST.replace("0.1.0", "one"),
    );
    let output = run
        .command()
        .arg("bundle")
        .arg(&run.dir)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(1));
    let err = text(&output.stderr);
    assert!(
        err.starts_with("error: Torchsnap would refuse manifest.toml"),
        "{err}"
    );
    assert!(!run.archive().exists());
}

#[test]
fn bundle_passes_on_the_hosts_warnings() {
    let manifest = MANIFEST.replace("wasm =", "colour = \"red\"\nwasm =");
    let run = Run::new(&format!("{}.0", GADGET_PACKAGE_API.track()), &manifest);
    let output = run
        .command()
        .arg("bundle")
        .arg(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(
        text(&output.stderr).contains("warning: Ignored the key `gadget.colour` of manifest.toml"),
        "{}",
        text(&output.stderr)
    );
}

#[test]
fn bundle_without_a_build_packs_a_built_gadget_and_runs_no_cargo() {
    let run = Run::new(
        &format!("{}.0", GADGET_PACKAGE_API.track()),
        &stamped_manifest(),
    );
    write(&run.component(), b"\0asm");
    let output = run
        .command()
        .args(["torchsnap", "bundle", "--no-build"])
        .arg(&run.dir)
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(run.archive().exists());
    assert!(recorded_calls(&run.sandbox.root).is_empty());
    let out = text(&output.stdout);
    assert!(out.contains("demo.torchsnap"), "{out}");
    assert!(out.contains(&GADGET_PACKAGE_API.track()), "{out}");
}

#[test]
fn bundle_without_a_build_takes_the_directory_after_the_flag_or_before_it() {
    let run = Run::new(
        &format!("{}.0", GADGET_PACKAGE_API.track()),
        &stamped_manifest(),
    );
    write(&run.component(), b"\0asm");
    let output = run
        .command()
        .arg("bundle")
        .arg(&run.dir)
        .arg("--no-build")
        .output()
        .expect("runs");
    succeeded(&output);
    assert!(run.archive().exists());
    assert!(recorded_calls(&run.sandbox.root).is_empty());
}

#[test]
fn bundle_without_a_build_of_an_unbuilt_gadget_fails_with_the_way_out() {
    let run = Run::current();
    let output = run
        .command()
        .args(["bundle", "--no-build"])
        .arg(&run.dir)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(1));
    let err = text(&output.stderr);
    assert!(err.starts_with("error: "), "{err}");
    assert!(err.contains("cargo torchsnap build"), "{err}");
    assert!(!run.archive().exists());
    assert!(recorded_calls(&run.sandbox.root).is_empty());
}

// =========================================================
// The command line itself
// =========================================================

#[test]
fn help_names_build_and_bundle() {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-torchsnap"))
        .args(["torchsnap", "--help"])
        .output()
        .expect("runs");
    succeeded(&output);
    let out = text(&output.stdout);
    let commands: Vec<&str> = out
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(commands.contains(&"build"), "{out}");
    assert!(commands.contains(&"bundle"), "{out}");
    assert!(out.contains("cargo torchsnap"), "{out}");
}

#[test]
fn bundle_help_names_the_no_build_flag() {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-torchsnap"))
        .args(["torchsnap", "bundle", "--help"])
        .output()
        .expect("runs");
    succeeded(&output);
    let out = text(&output.stdout);
    assert!(out.contains("--no-build"), "{out}");
}

#[test]
fn build_takes_no_no_build_flag() {
    let run = Run::current();
    let output = run
        .command()
        .args(["build", "--no-build"])
        .arg(&run.dir)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(2));
    assert!(recorded_calls(&run.sandbox.root).is_empty());
}

#[test]
fn pack_is_no_subcommand() {
    let run = Run::current();
    let output = run
        .command()
        .args(["torchsnap", "pack"])
        .arg(&run.dir)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(2));
    let err = text(&output.stderr);
    assert!(err.contains("unrecognized subcommand 'pack'"), "{err}");
    assert!(!run.archive().exists());
}
