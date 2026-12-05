// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `cargo-torchsnap` binary. Cargo starts it for `cargo torchsnap
//! ...` with the subcommand name as the first argument; started by hand it
//! takes the subcommands directly.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use torchsnap_gadget_manifest::chain::Chain;
use torchsnap_gadget_tool::{Options, build, package};

#[derive(Parser)]
#[command(name = "cargo-torchsnap", bin_name = "cargo torchsnap", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build a gadget, stamp its manifest and pack `<dir>.torchsnap`
    ///
    /// Builds the crate in DIR for wasm32-wasip2 in release mode, copies
    /// the component to the path `gadget.wasm` of its manifest.toml names,
    /// writes the gadget API of the SDK the crate resolves into the
    /// manifest (and `level` when it names none), refuses a manifest
    /// Torchsnap would refuse and packs the directory.
    Build {
        /// The gadget directory, holding Cargo.toml and manifest.toml
        #[arg(default_value = ".")]
        dir: PathBuf,
    },

    /// Pack an already built gadget into `<dir>.torchsnap`
    ///
    /// Checks the manifest as `build` does, requires the component at the
    /// path `gadget.wasm` names and packs the directory. Cargo does not
    /// run and the manifest is not changed.
    Pack {
        /// The gadget directory, holding manifest.toml and the component
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
}

fn main() -> ExitCode {
    let mut args: Vec<OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|name| name == "torchsnap") {
        args.remove(1);
    }
    let outcome = match Cli::parse_from(args).command {
        Command::Build { dir } => build(&dir, &Options::from_environment()).map(|built| {
            let summary = format!(
                "Packed {} (gadget API {}, {} members)",
                built.archive.display(),
                built.api,
                built.members.len()
            );
            (summary, built.warnings)
        }),
        Command::Pack { dir } => package(&dir).map(|packed| {
            let summary = format!(
                "Packed {} ({} members)",
                packed.archive.display(),
                packed.members.len()
            );
            (summary, packed.warnings)
        }),
    };
    match outcome {
        Ok((summary, warnings)) => {
            for warning in &warnings {
                eprintln!("warning: {warning}");
            }
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {}", Chain(&error));
            ExitCode::FAILURE
        }
    }
}
