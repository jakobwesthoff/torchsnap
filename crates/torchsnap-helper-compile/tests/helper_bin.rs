// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The real `torchsnap-helper-compile` binary, as cargo built it for this
//! test, started and called through the supervisor.

use std::time::{Duration, Instant};

use serde_bytes::ByteBuf;
use torchsnap_base::helper::{CallError, Limits, Program, Supervisor};
use torchsnap_helper_compile::{
    ANSWER_COMPONENT, COMPILE_FAILED, Compile, CompileRequest, engine_config, engine_hash,
};
use wasmtime::Engine;

fn start() -> Supervisor<Compile> {
    let engine = Engine::new(&engine_config()).expect("the config is valid");
    Supervisor::<Compile>::start(
        &Program::at(env!("CARGO_BIN_EXE_torchsnap-helper-compile")),
        &engine_hash(&engine),
        Limits::new(256 * 1024 * 1024),
        None,
    )
    .expect("the helper starts with this build's engine hash")
}

fn compile_request(wasm: &[u8]) -> CompileRequest {
    CompileRequest {
        wasm: ByteBuf::from(wasm.to_vec()),
    }
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

#[test]
fn the_binary_compiles_what_precompile_component_returns() {
    let mut helper = start();

    let answer = helper
        .call(&compile_request(&ANSWER_COMPONENT), deadline())
        .expect("the component compiles");
    let ended = helper.close(Duration::from_secs(10));

    let expected = Engine::new(&engine_config())
        .expect("the config is valid")
        .precompile_component(&ANSWER_COMPONENT)
        .expect("the component compiles");
    assert!(*answer.compiled == expected, "the bytes differ");
    assert!(ended.status.success(), "{ended:?}");
}

#[test]
fn the_binary_reports_invalid_wasm_and_serves_on() {
    let mut helper = start();

    let error = helper
        .call(&compile_request(b"not a component"), deadline())
        .err()
        .expect("nothing to compile");
    let after = helper.call(&compile_request(&ANSWER_COMPONENT), deadline());

    assert!(
        matches!(&error, CallError::Failed(failure) if failure.code == COMPILE_FAILED),
        "{error:?}"
    );
    assert!(after.is_ok(), "the helper serves the next request");
}
