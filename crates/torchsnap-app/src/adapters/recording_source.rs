// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget source for tests that records how its files were read, to show
//! that a reader passes the limit it owes.

use std::path::Path;
use std::sync::Mutex;

use torchsnap_gadget_runtime::manifest::Manifest;
use torchsnap_gadget_services::gadget_source::source::GadgetSource;

/// Serves `bytes` for every path and notes each read: the limit of a
/// capped read, the path of an uncapped one.
pub struct RecordingSource {
    manifest: Manifest,
    bytes: Vec<u8>,
    capped: Mutex<Vec<(String, u64)>>,
    uncapped: Mutex<Vec<String>>,
}

impl RecordingSource {
    /// A gadget named `pictured` whose manifest icon is `icon`.
    pub fn new(icon: &str, bytes: &[u8]) -> Self {
        let manifest = Manifest::parse(&format!(
            r#"
            [gadget]
            id = "pictured"
            name = "Pictured"
            description = "Has an icon file"
            version = "1.0.0"
            wasm = "pictured.wasm"
            icon = "{icon}"
            api = "0.14"
            "#
        ))
        .expect("the manifest parses");
        Self {
            manifest,
            bytes: bytes.to_vec(),
            capped: Mutex::new(Vec::new()),
            uncapped: Mutex::new(Vec::new()),
        }
    }

    /// The path and limit of every capped read so far.
    pub fn capped_reads(&self) -> Vec<(String, u64)> {
        self.capped
            .lock()
            .expect("no test panics while reading")
            .clone()
    }

    /// The path of every uncapped read so far.
    pub fn uncapped_reads(&self) -> Vec<String> {
        self.uncapped
            .lock()
            .expect("no test panics while reading")
            .clone()
    }
}

impl GadgetSource for RecordingSource {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn read_file(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        self.uncapped
            .lock()
            .expect("no test panics while reading")
            .push(path.to_owned());
        Ok(self.bytes.clone())
    }

    fn read_file_capped(&self, path: &str, cap: u64) -> anyhow::Result<Vec<u8>> {
        self.capped
            .lock()
            .expect("no test panics while reading")
            .push((path.to_owned(), cap));
        Ok(self.bytes.clone())
    }

    fn file_exists(&self, _path: &str) -> anyhow::Result<bool> {
        Ok(true)
    }

    fn root_path(&self) -> &Path {
        Path::new("/recording-source")
    }
}
