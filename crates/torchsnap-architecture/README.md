# torchsnap-architecture

This crate tests how Torchsnap's code is put together: which crate may
depend on which, which module of the app may name which, and a few things
no source file may do. The compiler doesn't check these rules, so a test
does. ADR 77 and ADR 213 say why the borders are where they are.

The crate has no code of its own. The rules are the integration test
`tests/architecture/`, which reads the workspace's manifests,
`cargo metadata` and the Rust sources. It depends on no workspace crate, so
it builds without GPUI. You run it with:

```sh
cargo test -p torchsnap-architecture
```

`tests/architecture/main.rs` lists the kinds of rule and the module that
holds each one. A new crate under `crates/` is found there and needs a
`CrateRule` or a row in `CORE_FAMILY_LAYERS`, both in
`tests/architecture/dependencies.rs`.
