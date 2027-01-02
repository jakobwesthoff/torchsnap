// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget runtime of core writes its records through the console's
//! handle, never through the `log` crate and never to the terminal, so
//! that its records are readable in the host crates' own tests and carry the
//! gadget they are about (ADR 0037). The rest of core uses `log`.

use std::path::{Path, PathBuf};

/// The paths below `crates/` that belong to the gadget runtime.
const HANDLE_PATHS: &[&str] = &[
    "torchsnap-gadget-runtime/src",
    "torchsnap-gadget-host/src",
    "torchsnap-gadget-services/src/gadget_source",
    "torchsnap-gadget-services/src/caps",
];

/// The files below [`HANDLE_PATHS`] that may use `log`.
const LOG_PATHS: &[&str] = &[
    // The dispatch thread reports a panic in a settings reaction.
    "torchsnap-gadget-host/src/settings_dispatch.rs",
    // Says on the test run's output that a test skipped.
    "torchsnap-gadget-host/src/host_services_tests/built_gadget.rs",
];

fn rust_files(path: &Path, files: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).expect("a source directory reads") {
            rust_files(&entry.expect("a directory entry reads").path(), files);
        }
    } else if path.extension().is_some_and(|ext| ext == "rs") {
        files.push(path.to_path_buf());
    }
}

fn handle_path_files() -> Vec<PathBuf> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for path in HANDLE_PATHS {
        rust_files(&src.join(path), &mut files);
    }
    for path in LOG_PATHS {
        let excepted = src.join(path);
        let before = files.len();
        files.retain(|file| *file != excepted);
        assert_eq!(files.len() + 1, before, "{path} is no checked file");
    }
    files.sort();
    files
}

/// The lines of `source` that call a banned way of writing. Comment
/// lines are skipped.
fn offending_lines(source: &str) -> Vec<(usize, &str)> {
    const BANNED: &[&str] = &[
        "log::trace!",
        "log::debug!",
        "log::info!",
        "log::warn!",
        "log::error!",
        "eprintln!",
        "println!",
    ];
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter(|(_, line)| BANNED.iter().any(|banned| line.contains(banned)))
        .map(|(index, line)| (index + 1, line))
        .collect()
}

#[test]
fn the_gadget_runtime_writes_through_the_console_handle_only() {
    let files = handle_path_files();
    assert!(files.len() > 20, "the walk found {} files", files.len());
    let offenders: Vec<String> = files
        .iter()
        .flat_map(|file| {
            let source = std::fs::read_to_string(file).expect("a source file reads");
            offending_lines(&source)
                .into_iter()
                .map(|(line, text)| format!("{}:{line}: {}", file.display(), text.trim()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(offenders.is_empty(), "{offenders:#?}");
}

#[test]
fn a_planted_log_call_and_a_planted_print_are_caught() {
    let planted = "fn f() {\n    log::warn!(\"x\");\n    eprintln!(\"y\");\n    // println! in a comment\n}\n";
    let lines: Vec<usize> = offending_lines(planted)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(lines, [2, 3]);
}
