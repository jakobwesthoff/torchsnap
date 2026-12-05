# Building only the test binary a run needs (2026-11-25)

Measured on macOS with the kache build cache, writes read from the disk's
write counter around each command.

- After a change in `torchsnap-base`, `cargo test -p <crate> --lib` wrote
  0.01 GB against 1.28 GB for `cargo test --workspace --lib`.
- After a change in `torchsnap-ui`, the same pair wrote 0.12 GB against
  0.40 GB.
- `-p` resolves features for that one package, so in a working copy that
  has not built that feature set yet it recompiles large parts of the
  graph; `--workspace --test <name>` keeps the workspace's features.

The recipes `just test-target`, `just test-unit` and `just test-repeat`
came out of this measurement.
