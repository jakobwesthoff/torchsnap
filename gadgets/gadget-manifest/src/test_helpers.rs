// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The manifest the unit tests of this crate build on. The host keeps
//! its own copy beside its archive builders (`test_helpers` in
//! `gadget_source` of `torchsnap-gadget-services`), for the tests that stay
//! there.

/// Build a minimal valid manifest TOML for this host's gadget API,
/// optionally appending extra sections. Used by every manifest
/// sub-module's test suite to avoid repeating the full required-field
/// boilerplate.
pub fn minimal(extra: &str) -> String {
    minimal_declaring(&crate::api::GADGET_PACKAGE_API.track(), extra)
}

/// [`minimal`] for a gadget that declares `api`.
pub fn minimal_declaring(api: &str, extra: &str) -> String {
    format!(
        r#"
        [gadget]
        id = "test-gadget"
        name = "Test Gadget"
        description = "A test gadget"
        version = "0.1.0"
        wasm = "test.wasm"
        icon = "heroicons:beaker"
        api = "{api}"
        {extra}
        "#
    )
}

/// `toml` with this host's gadget API declared in its `[gadget]` table,
/// for the tests that write a manifest out in full.
pub fn declaring_hosts_api(toml: &str) -> String {
    toml.replacen(
        "[gadget]",
        &format!(
            "[gadget]\napi = \"{}\"",
            crate::api::GADGET_PACKAGE_API.track()
        ),
        1,
    )
}
