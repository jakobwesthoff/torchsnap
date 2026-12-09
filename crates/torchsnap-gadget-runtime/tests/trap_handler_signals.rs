// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! wasmtime's trap handler thread on macOS survives a signal it handles.
//!
//! On macOS wasmtime catches guest faults on a thread of its own that waits
//! for Mach exception messages. Once a process handles SIGCHLD (the command
//! capability's `tokio::process` installs such a handler), a signal can land
//! on that thread and interrupt its wait. wasmtime 49 aborted the whole
//! process on an interrupted wait (`mach_msg failed with 268451845
//! (10004005)`, wasmtime issue 14393); from 50 on the wait resumes.
//!
//! The kernel hands a process-directed signal to the first thread that does
//! not block it, so the check controls the mask of every thread in the
//! process: the libtest harness would bring threads of its own that take the
//! signals first, hence this file's own `main` (`harness = false`). It also
//! creates a bare engine instead of a `WasmRuntime`, whose epoch ticker thread
//! would take the signals too.

#[cfg(target_os = "macos")]
fn main() {
    use std::panic::catch_unwind;

    const NAME: &str = "trap_handler_survives_a_caught_signal";

    // The arguments cargo passes on to a test binary: filters, `--skip`,
    // `--ignored`, `--list` and flags of libtest that take a value.
    let mut filters = Vec::new();
    let mut skips = Vec::new();
    let mut ignored_only = false;
    let mut list = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ignored" => ignored_only = true,
            "--list" => list = true,
            "--skip" => skips.extend(args.next()),
            "--test-threads" | "--format" | "--color" | "--logfile" | "-Z" => {
                args.next();
            }
            flag if flag.starts_with('-') => {}
            filter => filters.push(filter.to_owned()),
        }
    }

    let selected = (filters.is_empty() || filters.iter().any(|filter| NAME.contains(filter)))
        && !skips.iter().any(|skip| NAME.contains(skip.as_str()));
    if list {
        if selected && !ignored_only {
            println!("{NAME}: test");
        }
        return;
    }
    // The check is not ignored, so an `--ignored` run selects nothing.
    if !selected || ignored_only {
        println!("\nran 0 checks, 0 failed");
        return;
    }

    match catch_unwind(trap_handler::survives_a_caught_signal) {
        Ok(()) => println!("test {NAME} ... ok\n\nran 1 checks, 0 failed"),
        Err(_) => {
            println!("test {NAME} ... FAILED\n\nran 1 checks, 1 failed");
            std::process::exit(1);
        }
    }
}

#[cfg(target_os = "macos")]
mod trap_handler {
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// How many SIGCHLDs the handler below has run for.
    static CAUGHT: AtomicUsize = AtomicUsize::new(0);

    /// The SIGCHLD handler. It only counts: an atomic add is
    /// async-signal-safe.
    extern "C" fn count_signal(
        _signal: libc::c_int,
        _info: *mut libc::siginfo_t,
        _context: *mut libc::c_void,
    ) {
        CAUGHT.fetch_add(1, Ordering::Relaxed);
    }

    /// Blocks or unblocks SIGCHLD on the calling thread.
    fn mask_sigchld(how: libc::c_int) {
        // SAFETY: `sigemptyset` initialises the zeroed set before
        // `sigaddset` and `pthread_sigmask` read it, and both get a valid
        // pointer to it; no old mask is asked for.
        let status = unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, libc::SIGCHLD);
            libc::pthread_sigmask(how, &set, std::ptr::null_mut())
        };
        assert_eq!(status, 0, "pthread_sigmask({how}) for SIGCHLD");
    }

    pub fn survives_a_caught_signal() {
        // A handler with the flags `signal-hook-registry` uses for tokio's
        // SIGCHLD handler. It also replaces a `SIG_IGN` the process may have
        // inherited, under which a child's exit raises no signal at all.
        //
        // SAFETY: the action is zeroed, then filled with a handler of the
        // `SA_SIGINFO` signature and an initialised empty mask; no old action
        // is asked for.
        let status = unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = count_signal as *const () as libc::sighandler_t;
            action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(libc::SIGCHLD, &action, std::ptr::null_mut())
        };
        assert_eq!(status, 0, "sigaction for SIGCHLD");

        // wasmtime's thread inherits the mask of the thread that creates the
        // first engine. A test runner or shell may have started this process
        // with SIGCHLD blocked, which would keep every signal away from it.
        mask_sigchld(libc::SIG_UNBLOCK);

        // The crate builds wasmtime with Cranelift and without Winch.
        let mut config = wasmtime::Config::new();
        config.strategy(wasmtime::Strategy::Cranelift);
        let engine = wasmtime::Engine::new(&config).expect("an engine starts the trap handler");

        // From here on wasmtime's thread is the only one that can take a
        // SIGCHLD, so every child exit below interrupts its wait.
        mask_sigchld(libc::SIG_BLOCK);

        for _ in 0..200 {
            let status = std::process::Command::new("/usr/bin/true")
                .status()
                .expect("/usr/bin/true runs");
            assert!(status.success(), "/usr/bin/true exits 0: {status}");
        }

        // Only wasmtime's thread can have run the handler. A count of zero
        // means no signal reached it and the loop above proved nothing.
        assert!(
            CAUGHT.load(Ordering::Relaxed) > 0,
            "no SIGCHLD reached wasmtime's trap handler thread"
        );
        drop(engine);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
