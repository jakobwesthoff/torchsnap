// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the runtime turns WASM into the bytes of a compiled component: in a
//! compile helper process of its own, one per compile, so the compiler's
//! peak memory, a crash or a hang ends with that process. A helper that
//! does not start means a broken installation; the app never compiles in
//! its own process.

use std::path::Path;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use serde_bytes::ByteBuf;
use torchsnap_base::console::{Collector, Operation};
use torchsnap_base::helper::{CallError, Ended, Limits, Program, Supervisor};
use torchsnap_helper_compile::{ANSWER_COMPONENT, Compile, CompileRequest, EngineHash};
use wasmtime::Store;
use wasmtime::component::Linker;

use super::engine::WasmRuntime;
use super::{CompileFailed, into_anyhow};

/// Where compiles run.
pub enum Compiler {
    /// In the compile helper at this path, or `None` when the installation
    /// has none.
    Helper(Option<Program>),
    /// In this process, for the tests that do not test the helper.
    #[cfg(any(test, feature = "test-support"))]
    InProcess,
}

impl Compiler {
    /// The compile helper next to the running executable.
    pub fn bundled() -> Self {
        Self::Helper(Program::bundled::<Compile>())
    }
}

/// The largest answer the helper may send. Cranelift's output is about
/// 2.2 times its input, so a WASM of 64 MiB gives about 140 MiB.
const MAX_ANSWER: u32 = 256 * 1024 * 1024;

/// How long a helper that answered has to exit before it is killed.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// How many compiles run at once. Each helper holds a compiler's peak
/// memory, so the limit stays below the core count of large machines.
pub(crate) fn compile_slots() -> usize {
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4)
}

/// What Settings shows for a gadget whose compile found no helper to run.
pub(crate) const REINSTALL: &str = "Torchsnap could not start its compiler process. \
     The installation is incomplete; please reinstall.";

/// The installation has no compile helper next to the app.
#[derive(Debug, thiserror::Error)]
#[error("no compile helper next to the app")]
struct NotInstalled;

/// Compiles `wasm` in a helper started from `program`, which must report
/// `engine_hash`, and gives it until `limit` from now. The steps
/// `helper_start` and `compile` and, after a crash, the end of the helper's
/// stderr go into `op`.
pub(crate) fn compile_in_helper(
    program: Option<&Program>,
    engine_hash: &EngineHash,
    wasm: &[u8],
    limit: Duration,
    op: &Operation,
) -> anyhow::Result<Vec<u8>> {
    let mut helper = op.try_time("helper_start", || {
        let program =
            program.ok_or_else(|| CompileFailed::helper(NotInstalled, REINSTALL.to_owned()))?;
        Supervisor::<Compile>::start(program, engine_hash, Limits::new(MAX_ANSWER), None)
            .map_err(|error| CompileFailed::helper(error, REINSTALL.to_owned()))
    })?;
    let request = CompileRequest {
        wasm: ByteBuf::from(wasm.to_vec()),
    };
    let answer = op.try_time("compile", || {
        helper
            .call(&request, Instant::now() + limit)
            .map_err(|error| call_failed(error, limit, op))
    })?;
    helper.close(CLOSE_WAIT);
    Ok(answer.compiled.into_vec())
}

fn call_failed(error: CallError, limit: Duration, op: &Operation) -> anyhow::Error {
    let (reason, ended) = match &error {
        CallError::Failed(failure) => (format!("compile WASM component: {}", failure.text), None),
        CallError::TimedOut(ended) => (
            format!("compiling took longer than {} s", limit.as_secs()),
            Some(ended),
        ),
        // No compile hands out a `Killer`, and a helper that breaks the
        // protocol is as broken as one that crashed.
        CallError::Killed(ended) | CallError::Crashed(ended) | CallError::Protocol(_, ended) => (
            format!(
                "the compiler process ended unexpectedly ({})",
                status(ended)
            ),
            Some(ended),
        ),
    };
    if let Some(ended) = ended.filter(|ended| !ended.stderr_tail.is_empty()) {
        op.field("helper_stderr", ended.stderr_tail.as_str());
    }
    CompileFailed::helper(error, reason)
}

/// `signal 11` or `exit code 101`, as a user reads it.
fn status(ended: &Ended) -> String {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&ended.status) {
        return format!("signal {signal}");
    }
    match ended.status.code() {
        Some(code) => format!("exit code {code}"),
        None => ended.status.to_string(),
    }
}

/// Compiles [`ANSWER_COMPONENT`] with `runtime`'s compiler, maps the
/// result from a file in `dir` as a gadget's component is mapped, and
/// calls its export. Only the call runs mapped code, so only it fails
/// when this process may not run the code it maps.
pub fn check_compiler(runtime: &WasmRuntime, dir: &Path) -> anyhow::Result<()> {
    let op = Collector::new(false).log().op("compile.check");
    let compiled = runtime.precompile(&ANSWER_COMPONENT, &op);
    op.discard();
    let path = dir.join("answer.cwasm");
    std::fs::write(&path, compiled?).context("write the compiled check component")?;
    let component = runtime.deserialize_component(&path)?;

    let mut store = Store::new(runtime.engine(), ());
    // The engine checks the epoch; no ticker runs outside a gadget call,
    // so the deadline is never reached.
    store.set_epoch_deadline(1);
    let instance = Linker::new(runtime.engine())
        .instantiate(&mut store, &component)
        .map_err(into_anyhow)
        .context("instantiate the check component")?;
    let (answer,) = instance
        .get_typed_func::<(), (u32,)>(&mut store, "answer")
        .map_err(into_anyhow)
        .context("find the check component's export")?
        .call(&mut store, ())
        .map_err(into_anyhow)
        .context("run the check component's mapped code")?;
    anyhow::ensure!(
        answer == 42,
        "the check component answered {answer}, not 42"
    );
    Ok(())
}

/// A counting semaphore over the compiles of one runtime.
pub(crate) struct CompileSlots {
    free: Mutex<usize>,
    freed: Condvar,
}

impl CompileSlots {
    pub(crate) fn new(count: usize) -> Self {
        Self {
            free: Mutex::new(count),
            freed: Condvar::new(),
        }
    }

    /// Waits for a free slot and holds it until the returned guard drops.
    pub(crate) fn take(&self) -> CompileSlot<'_> {
        let mut free = self
            .freed
            .wait_while(
                self.free
                    .lock()
                    .expect("no panic while the slots are locked"),
                |free| *free == 0,
            )
            .expect("no panic while the slots are locked");
        *free -= 1;
        CompileSlot(self)
    }
}

pub(crate) struct CompileSlot<'a>(&'a CompileSlots);

impl Drop for CompileSlot<'_> {
    fn drop(&mut self) {
        *self
            .0
            .free
            .lock()
            .expect("no panic while the slots are locked") += 1;
        self.0.freed.notify_one();
    }
}

#[cfg(test)]
#[path = "compiler_tests.rs"]
mod tests;
