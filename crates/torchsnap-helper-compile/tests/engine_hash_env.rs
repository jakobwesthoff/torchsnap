// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's environment reaches its engine and the helper's cleared
//! environment does not, so a variable wasmtime reads into the engine
//! hash would make the two hashes differ. This file holds one test, as it
//! sets a variable of its own process.

use torchsnap_helper_compile::{engine_config, engine_hash};
use wasmtime::{Config, Engine, Strategy};

fn hash_of(config: &Config) -> String {
    engine_hash(&Engine::new(config).expect("the config is valid")).0
}

fn cranelift_with_wasmtime_defaults() -> Config {
    let mut config = Config::new();
    config.strategy(Strategy::Cranelift);
    config
}

#[test]
fn wasmtime_backtrace_details_does_not_change_the_engine_hash() {
    let shared_before = hash_of(&engine_config());
    let default_before = hash_of(&cranelift_with_wasmtime_defaults());

    // SAFETY: the only test of this binary, so no other thread reads the
    // environment while it changes.
    unsafe { std::env::set_var("WASMTIME_BACKTRACE_DETAILS", "1") };
    let shared_after = hash_of(&engine_config());
    let default_after = hash_of(&cranelift_with_wasmtime_defaults());

    assert_ne!(
        default_before, default_after,
        "the variable reaches a config that does not fix the setting"
    );
    assert_eq!(shared_before, shared_after);
}
