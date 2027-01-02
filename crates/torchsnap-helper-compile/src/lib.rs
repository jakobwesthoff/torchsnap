// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The compile helper: the helper kind [`Compile`], which turns the WASM
//! bytes of a gadget component into the bytes of its compiled component,
//! in a process of its own, so that the compiler's memory goes with that
//! process. The binary `torchsnap-helper-compile` serves it.
//!
//! The WASM bytes are the request's payload and the compiled bytes the
//! answer's payload, so the app streams them from the gadget source and
//! into the cache file without holding either.
//!
//! [`engine_config`] is the one wasmtime configuration of the app and of
//! the helper. Both build their engine from it, so the engine hash the
//! helper reports in its handshake is the app's, and the app can map what
//! the helper compiled.

use std::hash::{DefaultHasher, Hash, Hasher};

use serde::{Deserialize, Serialize};
use torchsnap_base::helper::{Failure, FailureCause, Helper, Payload, Serve};
use wasmtime::{Config, Engine, Strategy, WasmBacktraceDetails};

/// The helper kind that compiles gadget components.
pub struct Compile;

impl Helper for Compile {
    const NAME: &'static str = "compile";
    const PROTOCOL: u32 = 3;
    type Identity = EngineHash;
    /// The component's WASM bytes are the payload.
    type Request = ();
    /// The compiled bytes, the content of the cache file, are the payload.
    type Answer = ();
}

/// The engine's precompile compatibility as hex: two engines with the same
/// hash read each other's compiled components. It also names the cache
/// files of the compiled components.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineHash(pub String);

/// [`Failure::code`] of a component that does not compile. Its text is
/// wasmtime's outer message, such as `failed to parse WebAssembly module`.
pub const COMPILE_FAILED: u16 = 1;

/// The wasmtime configuration of the app's engine and the helper's.
pub fn engine_config() -> Config {
    let mut config = Config::new();
    config.wasm_component_model(true);
    // Cranelift's code answers a gadget view call faster than Winch's (1.3 to
    // 2.4 times in the measurements of 2026-12-08). Its compile peak of
    // about 200 MB stays in the compile helper, which ends after each
    // compile. See ADR 33.
    config.strategy(Strategy::Cranelift);
    // Gadget code may use the wide-arithmetic proposal's 128-bit integer
    // instructions, as it may since release 0.9.2.
    config.wasm_wide_arithmetic(true);
    // The deadline that stops a guest that computes too long, which needs
    // the compiled code to check the epoch.
    config.epoch_interruption(true);
    // `Config::new` reads `WASMTIME_BACKTRACE_DETAILS` into a setting that
    // is part of the engine hash. The helper runs with a cleared
    // environment, so the setting is fixed here and the app's environment
    // cannot make the two hashes differ.
    config.wasm_backtrace_details(WasmBacktraceDetails::Disable);
    config
}

/// The [`EngineHash`] of `engine`. `DefaultHasher::new` starts from fixed
/// keys, so the app and the helper, built by one toolchain, compute the
/// same hex for the same configuration.
pub fn engine_hash(engine: &Engine) -> EngineHash {
    let mut hasher = DefaultHasher::new();
    engine.precompile_compatibility_hash().hash(&mut hasher);
    EngineHash(format!("{:016x}", hasher.finish()))
}

/// Compiles `wasm` into the bytes of a compiled component for `engine`,
/// which `Component::deserialize_file` maps once they are in a file.
pub fn compile(engine: &Engine, wasm: &[u8]) -> wasmtime::Result<Vec<u8>> {
    engine.precompile_component(wasm)
}

/// A component of 142 bytes with one export, `answer() -> u32`, which
/// returns 42. A check that compiles, maps and calls it covers every step a
/// gadget's code takes, and the call is the step that fails when the
/// process may not run the code it mapped.
///
/// ```wat
/// (component
///   (core module $m
///     (func (export "answer") (result i32) i32.const 42))
///   (core instance $i (instantiate $m))
///   (func (export "answer") (result u32) (canon lift (core func $i "answer"))))
/// ```
pub const ANSWER_COMPONENT: [u8; 142] = [
    0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00, 0x01, 0x32, 0x00, 0x61, 0x73, 0x6d, 0x01, 0x00,
    0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f, 0x03, 0x02, 0x01, 0x00, 0x07, 0x0a, 0x01,
    0x06, 0x61, 0x6e, 0x73, 0x77, 0x65, 0x72, 0x00, 0x00, 0x0a, 0x06, 0x01, 0x04, 0x00, 0x41, 0x2a,
    0x0b, 0x00, 0x09, 0x04, 0x6e, 0x61, 0x6d, 0x65, 0x00, 0x02, 0x01, 0x6d, 0x02, 0x04, 0x01, 0x00,
    0x00, 0x00, 0x07, 0x05, 0x01, 0x40, 0x00, 0x00, 0x79, 0x06, 0x0c, 0x01, 0x00, 0x00, 0x01, 0x00,
    0x06, 0x61, 0x6e, 0x73, 0x77, 0x65, 0x72, 0x08, 0x06, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0b,
    0x0c, 0x01, 0x00, 0x06, 0x61, 0x6e, 0x73, 0x77, 0x65, 0x72, 0x01, 0x00, 0x00, 0x00, 0x1f, 0x0e,
    0x63, 0x6f, 0x6d, 0x70, 0x6f, 0x6e, 0x65, 0x6e, 0x74, 0x2d, 0x6e, 0x61, 0x6d, 0x65, 0x01, 0x06,
    0x00, 0x11, 0x01, 0x00, 0x01, 0x6d, 0x01, 0x06, 0x00, 0x12, 0x01, 0x00, 0x01, 0x69,
];

/// The helper's side of [`Compile`]: an engine of [`engine_config`]
/// without the epoch ticker, as it runs no guest code.
pub struct CompileServer {
    engine: Engine,
}

impl CompileServer {
    pub fn new() -> Self {
        Self {
            engine: Engine::new(&engine_config())
                .expect("the engine config is fixed and the tests build it"),
        }
    }
}

impl Default for CompileServer {
    fn default() -> Self {
        Self::new()
    }
}

impl Serve<Compile> for CompileServer {
    fn identity(&self) -> EngineHash {
        engine_hash(&self.engine)
    }

    /// Reads the whole WASM, then compiles it, and holds both in memory:
    /// they end with this process.
    fn handle(
        &mut self,
        (): (),
        wasm: &mut dyn std::io::Read,
    ) -> Result<((), Payload<'static>), Failure> {
        let mut bytes = Vec::new();
        let compiled = wasm
            .read_to_end(&mut bytes)
            .map_err(|error| failure(format!("read the WASM: {error}"), None))
            .and_then(|_| {
                compile(&self.engine, &bytes).map_err(|error| {
                    let causes: Vec<_> = error.chain().skip(1).map(ToString::to_string).collect();
                    let cause = (!causes.is_empty()).then(|| FailureCause(causes.join(": ")));
                    failure(error.to_string(), cause)
                })
            })?;
        let length = compiled.len() as u64;
        Ok(((), Payload::new(std::io::Cursor::new(compiled), length)))
    }
}

fn failure(text: String, cause: Option<FailureCause>) -> Failure {
    Failure {
        code: COMPILE_FAILED,
        text,
        cause,
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
