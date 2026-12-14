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
use torchsnap_gadget_tool::{Options, build, bundle, bundle_built};

#[derive(Parser)]
#[command(name = "cargo-torchsnap", bin_name = "cargo torchsnap", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build a gadget's component and stamp its manifest
    ///
    /// Builds the crate in DIR for wasm32-wasip2 in release mode, copies
    /// the component to the path `gadget.wasm` of its manifest.toml names,
    /// writes the gadget API of the SDK the crate resolves into the
    /// manifest and refuses a manifest Torchsnap would refuse.
    Build {
        /// The gadget directory, holding Cargo.toml and manifest.toml
        #[arg(default_value = ".")]
        dir: PathBuf,
    },

    /// Build a gadget and pack it into `<dir>.torchsnap`
    ///
    /// Does everything `build` does, then packs the directory into
    /// `<dir>.torchsnap` next to it.
    Bundle {
        /// Pack the component that is already built: check the manifest,
        /// require the component at the path `gadget.wasm` names, run no
        /// cargo and change no file
        #[arg(long)]
        no_build: bool,

        /// The gadget directory, holding Cargo.toml and manifest.toml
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
            let summary = format!("Built {} (gadget API {})", built.wasm.display(), built.api);
            (summary, built.warnings)
        }),
        Command::Bundle { no_build, dir } => {
            let bundled = if no_build {
                bundle_built(&dir)
            } else {
                bundle(&dir, &Options::from_environment())
            };
            bundled.map(|bundled| {
                let summary = format!(
                    "Packed {} (gadget API {}, {} members)",
                    bundled.archive.display(),
                    bundled.api,
                    bundled.members.len()
                );
                (summary, bundled.warnings)
            })
        }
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
