// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Bounded WASI waits
//
// A gadget needs no permission to wait: `thread::sleep` in a
// guest is a WASI clock subscription followed by a blocking
// `poll` or `block`. Those host calls hold the guest's thread
// for as long as the guest asks, and the epoch deadline cannot
// reach a guest that sits in the host. The two functions here
// replace wasmtime-wasi's and end a wait at the ceiling of the
// running call.
// =========================================================

use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

use wasmtime::StoreContextMut;
use wasmtime::component::{Linker, Resource, ResourceTable};
use wasmtime_wasi::runtime::in_tokio;
use wasmtime_wasi_io::bindings::wasi::io::poll::{Host as _, HostPollable as _};
use wasmtime_wasi_io::poll::DynPollable;

use super::state::GadgetState;

/// The instance the WASI poll interface is linked under.
const POLL_INTERFACE: &str = "wasi:io/poll@0.2.12";

/// A wait outside any call, which cannot happen while a guest runs.
const NO_CALL_WAIT: Duration = Duration::from_secs(3600);

/// A wait of the table, which the guest asked for.
type Wait<'a, T> = Pin<Box<dyn Future<Output = wasmtime::Result<T>> + 'a>>;

/// Replace `poll` and `pollable.block` of `linker` with versions that end at
/// the ceiling of the running call. Call after wasmtime-wasi is linked.
pub(crate) fn bound_blocking_waits(linker: &mut Linker<GadgetState>) -> wasmtime::Result<()> {
    linker.allow_shadowing(true);
    let mut poll = linker.instance(POLL_INTERFACE)?;
    poll.func_wrap(
        "poll",
        |mut store: StoreContextMut<'_, GadgetState>,
         (pollables,): (Vec<Resource<DynPollable>>,)| {
            let ready =
                wait_within_ceiling(store.data_mut(), |table| Box::pin(table.poll(pollables)))?;
            Ok((ready,))
        },
    )?;
    poll.func_wrap(
        "[method]pollable.block",
        |mut store: StoreContextMut<'_, GadgetState>, (pollable,): (Resource<DynPollable>,)| {
            wait_within_ceiling(store.data_mut(), |table| Box::pin(table.block(pollable)))
        },
    )?;
    linker.allow_shadowing(false);
    Ok(())
}

/// Run a wait on the call's table, giving up at the call's ceiling or when the
/// call is turned off. A wait that ends there traps the call like a deadline
/// does.
fn wait_within_ceiling<T>(
    state: &mut GadgetState,
    wait: impl for<'a> FnOnce(&'a mut ResourceTable) -> Wait<'a, T>,
) -> wasmtime::Result<T> {
    let _wait = state.budget.host_wait();
    let left = state
        .budget
        .remaining_ceiling(Instant::now())
        .unwrap_or(NO_CALL_WAIT);
    // A wait that is turned off ends the same way as a wait that ran into
    // the ceiling: a trap the budget explains by its abort flag.
    let signal = state.budget.abort_signal();
    let outcome = in_tokio(async {
        let ended = async {
            match &signal {
                Some(signal) => signal.wait().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            result = tokio::time::timeout(left, wait(&mut state.wasi_table)) => Some(result),
            () = ended => None,
        }
    });
    match outcome {
        Some(Ok(result)) => result,
        Some(Err(_elapsed)) => {
            state.budget.mark_ceiling_reached();
            Err(wasmtime::Trap::Interrupt.into())
        }
        None => Err(wasmtime::Trap::Interrupt.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_of_a_call_that_cannot_be_turned_off_ends_with_its_result() {
        let mut state = GadgetState::default_for_test();
        assert!(state.budget.abort_signal().is_none());

        let ready = wait_within_ceiling(&mut state, |_| Box::pin(async { Ok(7) }))
            .expect("the wait ends before any ceiling");

        assert_eq!(ready, 7);
    }
}
