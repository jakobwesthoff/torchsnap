---
title: "Remove four small repetitions in the gadget runtime and the installer"
kind: refactor
component: gadget-host
impact: low
origin: review
tags: [cleanup, simplification]
---
# Remove four small repetitions in the gadget runtime and the installer

Four places repeat code or keep code without a use. Each is one small commit, and any can be done alone. One reviewer in the cleanup review of 2026-12-26 found them. They were read in the code and not tried.

- **SQL handles.** `crates/torchsnap-gadget-runtime/src/runtime/host/sql.rs` writes the same `match self.wasi_table.get(..)` seven times: for execute, query, execute-batch, begin and vacuum on a database, and for commit and rollback on a transaction. Two helpers, `database(&handle, call)` and `transaction(&handle, call)`, replace them. About 50 lines go. `sql_tests.rs` and the transaction tests hold the texts.
- **An empty hook.** `LaneTarget::end_call` in `runtime/lane.rs` does nothing in both production targets (`guest_lane.rs`, `native_ui.rs`); only the fake in `lane_tests.rs` counts its calls. Remove it with its three call sites and the two assertions. The `end_call` of the request table and of the guest's output are other functions and stay.
- **Lane messages.** `warn`, `warn_session` and `debug` have the same bodies in `guest_lane.rs` and `native_ui.rs`. `LaneTarget` can ask for `fn console(&self) -> &Log` and provide the three itself. The fakes in `lane_tests.rs` then need a collector in place of their own lists, so look at them first. If they get longer, leave this one out.
- **A size as text.** `size_text` in `crates/torchsnap-install/src/permission_groups.rs`, the inner part of `database_text` in the same file and `size_text` in `crates/torchsnap-gadget-services/src/caps/sql_storage.rs` pick the largest unit that divides a number of bytes. `database_text` can call its neighbour today. Make the third one public and use it in the installer only if the texts for plain bytes ("1 byte") stay.

Effort: small.
