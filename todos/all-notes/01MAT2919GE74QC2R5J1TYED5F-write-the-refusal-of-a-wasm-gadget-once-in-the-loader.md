---
title: "Write the refusal of a WASM gadget once in the loader"
kind: refactor
component: gadget-host
impact: low
origin: review
tags: [cleanup, simplification, error-handling]
---
# Write the refusal of a WASM gadget once in the loader

`load_wasm_gadgets_with` in `crates/torchsnap-gadget-host/src/gadget_loader.rs` is a loop of about 180 lines that writes "log the error, record the failure, go on" five times. Two reviewers in the cleanup review of 2026-12-26 found this independently. It was read in the code and not tried.

## Today

The five places are: the source does not open, the id is reserved for a bundled gadget, the id is the old id of a renamed gadget, the display name is refused, and the gadget fails to load. Each calls `log_loader_error` and `record_load_failure`. Two further exits are skips and no failures: an id that an earlier root already loaded, and a gadget for another system. The full paths in the function (`torchsnap_gadget_services::gadget_source::source::GadgetSourceKind` and others) make it longer still.

## Proposal

One check function for the three refusals, and one failure arm:

```rust
/// Why a gadget of this root may not load, although its source opened.
fn check_allowed(source_kind: GadgetSourceKind, manifest: &Manifest,
                 bundled_ids: &[GadgetId], protected: &[ProtectedName]) -> anyhow::Result<()>
```

Import the types at the top of the file.

## Watch out for

- The order stays: the checks, then the duplicate id, then the warnings, then the name is protected, then the system check, then the load. A bundled gadget that fails to load must still own its name and its id.
- A source that does not open has no manifest, so that failure carries the file name and not the display name.
- The error texts stay as they are. `gadget_loader_tests.rs` covers them.

Done when `record_load_failure` is called in one or two places in the function.

Against it: the loop reads in order today, and the gain is about 30 lines.

Effort: small.

## Relations

- Relates to: [Loader accepts archives whose id shadows a built-in or differs from the file name](01KWH4J9BPTRAYF451YZD2145Q-loader-accepts-archives-whose-id-shadows-a-built-in-or-differs-from-the.md), which adds two more refusals to the same place
