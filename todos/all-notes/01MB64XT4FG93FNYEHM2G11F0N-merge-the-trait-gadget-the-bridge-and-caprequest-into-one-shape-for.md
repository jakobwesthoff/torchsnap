---
title: "Merge the trait Gadget, the bridge and CapRequest into one shape for WASM gadgets"
kind: refactor
component: gadget-host
status: needs-discussion
horizon: someday
origin: review
tags: [simplification, cleanup]
---
# Merge the trait Gadget, the bridge and CapRequest into one shape for WASM gadgets

The host still talks to a gadget through shapes that were made for two kinds of gadgets: native ones, compiled into the app, and WASM components. Only WASM gadgets are left (ADR 0123), so these shapes can become one, made for WASM gadgets alone. Three analyses of 2026-12-31 looked for what native gadgets left behind and found the two parts below.

## Decisions

- 2026-12-31, Jakob: the trait `Gadget` and `CapRequest` stay for now. A comment in the code says why the list exists.
- 2026-12-31, Jakob: they go when the system is rebuilt so that it can only hold WASM gadgets. Jakob leans to one refactoring of the bridge and the trait as a whole, merged into a new interface or into several, and is not sure yet that a trait which only tests need makes sense.
- 2026-12-31, Jakob: to be talked through before anyone builds it. It may come before version 1.0 or after it.

## Today

**The trait `Gadget`** (`crates/torchsnap-gadget-services/src/host_api/gadget_contract.rs`) says what the host can ask of a gadget: start, stop, search, run an action. In the app only `WasmGadgetBridge` (`crates/torchsnap-gadget-runtime/src/bridge/mod.rs`) implements it. About 18 test gadgets implement it too, most of them in the tests of the host. They hang in a start, crash at a chosen call or record the order of calls.

**`CapRequest`** (`crates/torchsnap-gadget-services/src/caps/mod.rs`) is a list between a gadget's manifest and its capabilities:

```text
manifest  ->  Vec<CapRequest>  ->  ProvisionedCaps
```

One function in the bridge writes the list from the manifest, and `build_provisioned_caps` in `crates/torchsnap-gadget-host/src/lib.rs` reads it. A native gadget had no manifest and wrote the list itself. `Settings` and `Frecency` are pushed for every gadget, yet their fields in `ProvisionedCaps` are an `Option`.

## What the analyses said

- All three would keep the trait as it is. Without it, each host test needs a WASM component built for it, or a fake of the whole runtime.
- For `CapRequest`, two of them propose that the host builds the capabilities from the manifest in one step. That touches about 125 places in 11 files, most of them tests, which use the list to put fakes in place of single capabilities. The risk is medium, as the code decides what a gadget may do.

## To settle in the discussion

1. What does the host talk to: the bridge itself, one new interface, or several?
2. How do the host's tests get a gadget that hangs, crashes or records, if the trait goes?
3. Does this happen together with the one run state of a gadget? Its variant D splits the same trait.
4. Before version 1.0 or after it?

The result needs a new ADR, as ADR 0123 keeps the trait.

## Relations

- Relates to: [Keep whether a gadget runs as one state instead of flags in host and runtime](01MAT2929M6EHC9A3ARKA8WTKN-keep-whether-a-gadget-runs-as-one-state-instead-of-flags-in-host-and.md), which changes the same trait
- Relates to: [Give the host tests one scripted gadget instead of a type for each behaviour](01M8MKGJDDGRM9FFHTXNDYD8J3-give-the-host-tests-one-scripted-gadget-instead-of-a-type-for-each.md), which leaves one test gadget to change

## Revisit when

The run state of a gadget is taken up, or the scope of version 1.0 is decided.
