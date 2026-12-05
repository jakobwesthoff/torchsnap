# torchsnap-architecture

The rules of ADR 0073 that the compiler does not enforce: which crate may
depend on which, which module of the app may name which, and a few
source-wide bans. The crate has no code of its own. The rules are the
integration test `tests/architecture/`, which reads the workspace's
manifests, `cargo metadata` and Rust sources. It depends on no workspace
crate, so it builds without GPUI.

```sh
cargo test -p torchsnap-architecture
```

`tests/architecture/main.rs` lists the kinds of rule and the module that
holds each one. A crate that joins the workspace is added to `CRATES` in
`tests/architecture/workspace.rs` and gets a `CrateRule` in
`tests/architecture/dependencies.rs`.
