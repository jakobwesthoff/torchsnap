// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use wasmtime::Store;
use wasmtime::component::{Component, Linker};

use super::*;

fn engine() -> Engine {
    Engine::new(&engine_config()).expect("the config is valid")
}

#[test]
fn the_server_reports_the_hash_of_an_engine_of_the_shared_config() {
    assert_eq!(
        Serve::<Compile>::identity(&CompileServer::new()),
        engine_hash(&engine())
    );
}

/// The hash covers the compiler and its flags, so a config that names
/// Cranelift and is otherwise the shared one hashes the same only when
/// the shared config compiles with Cranelift too.
#[test]
fn the_shared_config_compiles_with_cranelift() {
    let mut cranelift = engine_config();
    cranelift.strategy(Strategy::Cranelift);
    let cranelift = Engine::new(&cranelift).expect("the config is valid");

    assert_eq!(engine_hash(&cranelift), engine_hash(&engine()));
}

#[test]
fn the_engine_hash_is_sixteen_hex_digits() {
    let EngineHash(hex) = engine_hash(&engine());

    assert_eq!(hex.len(), 16, "{hex}");
    assert!(hex.chars().all(|c| c.is_ascii_hexdigit()), "{hex}");
}

#[test]
fn the_server_answers_what_precompile_component_returns() {
    let mut server = CompileServer::new();

    let ((), mut payload) = server
        .handle((), &mut ANSWER_COMPONENT.as_slice())
        .expect("the component compiles");
    let mut compiled = Vec::new();
    std::io::Read::read_to_end(&mut payload.reader, &mut compiled).expect("a cursor reads");

    let expected = engine()
        .precompile_component(&ANSWER_COMPONENT)
        .expect("the component compiles");
    assert_eq!(payload.length, expected.len() as u64);
    assert!(compiled == expected, "the bytes differ");
}

#[test]
fn invalid_wasm_fails_with_wasmtimes_outer_message_and_its_cause() {
    let mut server = CompileServer::new();

    let failure = server
        .handle((), &mut b"not a component".as_slice())
        .expect_err("nothing to compile");

    assert_eq!(failure.code, COMPILE_FAILED);
    assert_eq!(failure.text, "failed to parse WebAssembly module");
    let cause = failure.cause.expect("wasmtime names a cause").0;
    assert!(cause.contains("magic header not detected"), "{cause}");
}

/// What the helper compiles, an engine of the same config maps and runs.
#[test]
fn the_compiled_answer_component_maps_and_returns_42() {
    let engine = engine();
    let compiled = compile(&engine, &ANSWER_COMPONENT).expect("compiles");

    // SAFETY: the bytes come from `precompile_component` of an engine with
    // the same config, just above.
    let component = unsafe { Component::deserialize(&engine, &compiled) }.expect("the bytes map");
    let mut store = Store::new(&engine, ());
    // No epoch ticker runs, so a deadline one tick away is never reached.
    store.set_epoch_deadline(1);
    let instance = Linker::new(&engine)
        .instantiate(&mut store, &component)
        .expect("instantiates");
    let answer = instance
        .get_typed_func::<(), (u32,)>(&mut store, "answer")
        .expect("the export")
        .call(&mut store, ())
        .expect("the call returns");

    assert_eq!(answer, (42,));
}

#[test]
fn the_app_looks_for_the_executable_this_package_builds() {
    // `tools/list-helpers` holds the table's package to
    // `torchsnap-helper-<name>`; this holds the kind's name to the package.
    assert_eq!(
        torchsnap_base::helper::executable_name::<Compile>(),
        format!("{}{}", env!("CARGO_PKG_NAME"), std::env::consts::EXE_SUFFIX)
    );
}
