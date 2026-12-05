---
title: "Hold the SDK test fakes to the host's size limits on files, HTTP bodies and SQL"
kind: bug
component: gadget-sdk
origin: review
tags: [gpui-rewrite, rewrite-review, testing]
---
# Hold the SDK test fakes to the host's size limits on files, HTTP bodies and SQL

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding F4, steps R1 and U2). The SDK's `testing` fakes were written in R1; U2 then added size caps to the host that the fakes do not apply, so a gadget test passes where the host refuses the same call.

## Problem

`gadgets/gadget-sdk/src/testing/host.rs`: `http::fetch` (around lines 281-303) returns the canned response whole and ignores `request.max_body_size`; `filesystem::resolve` (around 359-380) returns whatever `put_file` stored; the in-memory SQLite (around 538-567) runs with default limits and no result accounting. The host refuses a file over 16 MiB (`crates/torchsnap-core/src/caps/filesystem.rs`, `READ_CAP`, an `io` error "the file is longer than the 16777216-byte read limit"), caps an HTTP body at 16 MiB and honours a lower `max_body_size` (`caps/http.rs` around 157-162), and limits a gadget's SQL to 16 MiB per value, 256 columns and a 16 MiB result (`storage/sql_storage.rs` around 607 and 623-630; `wasm/host/sql.rs`, `MAX_RESULT_BYTES`). Commit `37d14c17` set out to make the fakes match the host; U2, later in the range, widened the gap again. Read in the code, 2026-11-20.

## Impact

A gadget test that stores a 20 MiB file, cans a 20 MiB body, sets `max_body_size` below the canned body or selects a 20 MiB blob is green, while the host answers with an `io` error, an HTTP error or "the result is larger than 16777216 bytes".

## Suggested fix

The fakes refuse a stored file over 16 MiB with the host's `FsError::Io` text, a canned body over `min(max_body_size, 16 MiB)` with the host's error variant, and set `SQLITE_LIMIT_LENGTH`, `SQLITE_LIMIT_COLUMN` and the result accounting of `materialize_row` on the fake connection. The constants come from one place (the model crate `gadgets/gadget-ui`), or a core test pins the SDK's copies equal to the host's.

## Test

In `gadgets/gadget-sdk/src/testing/tests.rs`: a file, a response and a result over the host's cap are each refused by the fake with the host's error (red today: all three succeed).
