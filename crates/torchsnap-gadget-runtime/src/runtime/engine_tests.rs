// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::WasmRuntime;

/// A core module with one function that adds two 128-bit integers, each
/// given as two `i64` halves, with the wide-arithmetic proposal's
/// `i64.add128`. Raw bytes, as a text format is not a dependency.
const ADD128_MODULE: &[u8] = &[
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic, version 1
    // Type section: one type, (i64 i64 i64 i64) -> (i64 i64).
    0x01, 0x0a, 0x01, 0x60, 0x04, 0x7e, 0x7e, 0x7e, 0x7e, 0x02, 0x7e, 0x7e,
    // Function section: one function of type 0.
    0x03, 0x02, 0x01, 0x00,
    // Code section: one body without locals: local.get 0 to 3,
    // i64.add128 (0xfc 0x13), end.
    0x0a, 0x0e, 0x01, 0x0c, 0x00, 0x20, 0x00, 0x20, 0x01, 0x20, 0x02, 0x20, 0x03, 0xfc, 0x13, 0x0b,
];

/// The compile helper compiles for an engine of `engine_config`, so the
/// runtime's engine must report that engine's hash.
#[test]
fn the_runtime_reports_the_hash_of_the_shared_engine_config() {
    let runtime =
        WasmRuntime::new(crate::runtime::Compiler::InProcess).expect("the runtime builds");
    let shared = wasmtime::Engine::new(&torchsnap_helper_compile::engine_config())
        .expect("the shared config is valid");

    assert_eq!(
        runtime.engine_hash(),
        torchsnap_helper_compile::engine_hash(&shared)
    );
}

/// Gadget code may use the 128-bit integer instructions; the 0.16.0
/// release promised it, and Winch leaves the proposal off unless the
/// engine asks for it.
#[test]
fn a_gadget_may_use_the_wide_arithmetic_instructions() {
    let runtime =
        WasmRuntime::new(crate::runtime::Compiler::InProcess).expect("the runtime builds");

    let compiled = wasmtime::Module::new(runtime.engine(), ADD128_MODULE);

    compiled.expect("the engine accepts i64.add128");
}
