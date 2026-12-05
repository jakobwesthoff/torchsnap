// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the table of the embedded Heroicons: one `include_bytes!` per
//! SVG in `assets/heroicons/`, sorted by name so lookups can bisect.

use std::fmt::Write as _;
use std::path::Path;

#[expect(
    clippy::disallowed_macros,
    reason = "a build script talks to cargo on stdout"
)]
fn main() {
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets the manifest dir");
    let icons_dir = Path::new(&manifest_dir).join("assets/heroicons");
    println!("cargo:rerun-if-changed=assets/heroicons");

    let mut names: Vec<String> = std::fs::read_dir(&icons_dir)
        .expect("assets/heroicons exists")
        .map(|entry| entry.expect("a readable entry").file_name())
        .filter_map(|file| file.to_str().map(str::to_owned))
        .filter_map(|file| file.strip_suffix(".svg").map(str::to_owned))
        .collect();
    names.sort();

    let mut table = String::from("pub static HEROICONS: &[(&str, &[u8])] = &[\n");
    for name in &names {
        let file = icons_dir.join(format!("{name}.svg"));
        // `{:?}` escapes the path as a Rust string literal.
        writeln!(
            table,
            "    ({name:?}, include_bytes!({:?})),",
            file.display().to_string()
        )
        .expect("writing to a String");
    }
    table.push_str("];\n");

    let out_dir = std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR");
    std::fs::write(Path::new(&out_dir).join("heroicons.rs"), table).expect("OUT_DIR is writable");
}
