# torchsnap-architecture

The rules of ADR 0033 and 0086 that the compiler does not enforce: which crate may
depend on which, which module of the app may name which, and a few
source-wide bans. The crate has no code of its own. The rules are the
integration test `tests/architecture/`, which reads the workspace's
manifests, `cargo metadata` and Rust sources. It depends on no workspace
crate, so it builds without GPUI.

```sh
cargo test -p torchsnap-architecture
```

`tests/architecture/main.rs` lists the kinds of rule and the module that
holds each one. A new crate under `crates/` is found there and needs a
`CrateRule` or a row in `CORE_FAMILY_LAYERS`, both in
`tests/architecture/dependencies.rs`.
