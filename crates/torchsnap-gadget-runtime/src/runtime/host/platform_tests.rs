// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use bindings::torchsnap::host::platform::{Arch, Host, Os};

#[test]
fn the_os_is_the_one_the_host_was_built_for() {
    let os = GadgetState::default_for_test().current_os();

    match std::env::consts::OS {
        "macos" => assert!(matches!(os, Os::Macos), "{os:?}"),
        "linux" => assert!(matches!(os, Os::Linux), "{os:?}"),
        "windows" => assert!(matches!(os, Os::Windows), "{os:?}"),
        other => assert!(matches!(&os, Os::Other(name) if name == other), "{os:?}"),
    }
}

#[test]
fn the_arch_is_the_one_the_host_was_built_for() {
    let arch = GadgetState::default_for_test().current_arch();

    match std::env::consts::ARCH {
        "x86_64" => assert!(matches!(arch, Arch::X8664), "{arch:?}"),
        "aarch64" => assert!(matches!(arch, Arch::Aarch64), "{arch:?}"),
        other => assert!(
            matches!(&arch, Arch::Other(name) if name == other),
            "{arch:?}"
        ),
    }
}

#[test]
fn the_local_time_is_the_hosts_clock_with_its_offset() {
    let before = torchsnap_base::time::local_now();
    let read = GadgetState::default_for_test().local_now();
    let after = torchsnap_base::time::local_now();

    assert!(
        (before.unix_seconds..=after.unix_seconds).contains(&read.unix_seconds),
        "{} outside {}..={}",
        read.unix_seconds,
        before.unix_seconds,
        after.unix_seconds
    );
    // A switch of daylight saving time between the readings leaves the
    // offset at one of the two.
    assert!(
        [before.utc_offset_seconds, after.utc_offset_seconds].contains(&read.utc_offset_seconds),
        "{} is neither {} nor {}",
        read.utc_offset_seconds,
        before.utc_offset_seconds,
        after.utc_offset_seconds
    );
}
