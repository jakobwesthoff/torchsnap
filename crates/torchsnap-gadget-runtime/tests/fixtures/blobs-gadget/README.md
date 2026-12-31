# The blobs test gadget

This fixture tests blobs, the content a gadget works with while the host
keeps the bytes. It calls the host's `blobs` interface through the WIT
directly, without the SDK. Its `search` runs one case per query:

- `roundtrip` makes a blob, reads it in parts and asks for more than one
  read gives.
- `hold` makes blobs of 128 KiB and keeps every one, so it runs into its
  memory limit.
- `cycle` makes the same blobs but drops each one, so it stays below the
  limit.
- `keep` keeps one small blob, so a test can end the instance while a
  handle is open.
- `store` writes 2 MiB into the database from one small buffer, copies the
  stored blob and reads the copy, so the test can bound the instance's
  memory far below the content.
- `picture` stores the PNG of `images-gadget` as the blob `pic` and answers an
  inline view that shows it.

A case that gets an answer it does not expect panics, which fails the
call. Rebuild `blobs_gadget.wasm` with `just build-test-fixtures` after a
change to `src/lib.rs` or to the WIT world.

The fixture also has a view, `pictures`. When it opens, it stores the same PNG
if it is missing and shows it.
