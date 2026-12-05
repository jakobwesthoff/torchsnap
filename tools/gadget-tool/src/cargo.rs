// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Runs `cargo build` for a gadget and finds the component it wrote.

use std::ffi::OsStr;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use cargo_metadata::{Message, TargetKind};

use crate::error::Error;
use crate::inspect::GADGET_TARGET;

/// Builds the gadget whose cargo manifest is `cargo_toml` for the gadget
/// target in release mode and returns the `.wasm` component cargo reports
/// for it. Cargo's own output reaches the terminal.
///
/// Cargo is asked for JSON messages so the component's path comes from
/// cargo itself: the crate's `[lib] name`, a `CARGO_TARGET_DIR` and a
/// `target-dir` setting all move it.
pub fn compile(cargo: &OsStr, cargo_toml: &Path) -> Result<PathBuf, Error> {
    let mut child = Command::new(cargo)
        .current_dir(cargo_toml.parent().unwrap_or(Path::new(".")))
        .args([
            "build",
            "--release",
            "--target",
            GADGET_TARGET,
            "--manifest-path",
        ])
        .arg(cargo_toml)
        .args(["--message-format", "json-render-diagnostics"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|source| Error::CargoNotRun {
            program: cargo.to_string_lossy().into_owned(),
            source,
        })?;

    let stdout = child.stdout.take().expect("stdout is piped");
    let mut component = None;
    for message in Message::parse_stream(BufReader::new(stdout)) {
        match message.map_err(Error::CargoOutput)? {
            Message::CompilerArtifact(artifact)
                if artifact.manifest_path == cargo_toml
                    && artifact.target.kind.contains(&TargetKind::CDyLib) =>
            {
                component = artifact
                    .filenames
                    .iter()
                    .find(|file| file.extension() == Some("wasm"))
                    .map(|file| file.clone().into_std_path_buf());
            }
            Message::TextLine(line) => eprintln!("{line}"),
            _ => {}
        }
    }

    let status = child.wait().map_err(Error::CargoOutput)?;
    if !status.success() {
        return Err(Error::BuildFailed { status });
    }
    component.ok_or(Error::NoCdylib)
}
