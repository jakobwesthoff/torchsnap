// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

fn main() {
    // Cargo caches proc macro expansions based on input tokens,
    // not external files the macro reads. wasmtime's `bindgen!`
    // reads the WIT directory, `deps/` included, at compile time. Without
    // this directive, editing a WIT file does not trigger a recompile, leaving the
    // linker with stale interface signatures that reject rebuilt WASM
    // gadgets.
    println!("cargo:rerun-if-changed=../../gadgets/gadget-sdk/wit");
}
