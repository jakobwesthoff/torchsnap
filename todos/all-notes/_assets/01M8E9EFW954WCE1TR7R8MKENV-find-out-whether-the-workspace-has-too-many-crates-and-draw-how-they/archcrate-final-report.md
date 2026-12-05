# The architecture rules in a crate of their own (2026-11-25)

Measured on macOS with the kache build cache.

The architecture test moved from `torchsnap-app` into the crate
`torchsnap-architecture`, which depends on no other crate of the
workspace (dev-dependencies `syn`, `proc-macro2`, `serde_json`). After a
one-line change in `crates/torchsnap-ui/src/lib.rs`, `cargo test -p
torchsnap-architecture` took 2 s and wrote 0.00 GB; in its old place, as a
test of `torchsnap-app`, the same run took 66 s and wrote 0.93 GB. The
measurement ran while another build was active, so the figures are upper
bounds. The test count stayed 109.
