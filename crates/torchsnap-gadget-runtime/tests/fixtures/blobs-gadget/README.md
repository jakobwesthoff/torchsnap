# The blobs test gadget

This fixture tests blobs, the content a gadget works with while the host
keeps the bytes. It calls the host's `blobs` interface through the WIT
directly, without the SDK. Its `search` runs one case per query:

- `roundtrip` makes a blob, reads it in parts and asks for more than one
  read gives.
- `hold` makes blobs of 8 MiB and keeps every one, so it runs into its
  memory limit.
- `cycle` makes the same blobs but drops each one, so it stays below the
  limit.
- `keep` keeps one small blob, so a test can end the instance while a
  handle is open.

A case that gets an answer it does not expect panics, which fails the
call. Rebuild `blobs_gadget.wasm` with `just build-test-fixtures` after a
change to `src/lib.rs` or to the WIT world.
