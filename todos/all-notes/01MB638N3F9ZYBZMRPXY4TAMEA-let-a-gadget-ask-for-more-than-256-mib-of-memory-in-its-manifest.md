---
title: "Let a gadget ask for more than 256 MiB of memory in its manifest"
kind: feature
component: gadget-host
horizon: someday
origin: discussion
tags: [memory, capabilities, api-design]
---
# Let a gadget ask for more than 256 MiB of memory in its manifest

A gadget that needs more than 256 MiB of memory for a task cannot get it: every gadget has the same limit, which is fixed in the code. A key in the manifest would let the author ask for more, and the install dialog would show it to the user. No gadget needs this today.

## Today

`GuestLimits` in `crates/torchsnap-gadget-runtime/src/runtime/limits.rs` sets `memory_bytes` to 256 MiB for all gadgets, and `GuestLimiter` charges every growth of a gadget's memory against it. When a growth is refused, Rust's allocator in the gadget aborts, so the call fails and the gadget counts as crashed.

Large content rarely needs a higher limit. The host hands it to the gadget as a blob, a reference to bytes that stay in the host, such as a copied picture. Such blobs have a bound of their own, 1 GiB for each gadget. Only a blob that the gadget makes itself counts against the 256 MiB (ADR 187).

## Proposal

```toml
[limits]
memory = "512 MiB"   # 256 MiB without it
```

- The key works like `max-size` of `[storage.sql]`: a whole number of KiB, MiB or GiB. Another form refuses the manifest. A value past the cap of the host is held to the cap, with a warning in the gadget's console.
- The cap is 1 GiB, as the memory is missing for everything else on the computer.
- The install review names a limit above 256 MiB, and an update that raises it counts as a changed permission.
- `GuestLimits` is one value for the whole runtime today (`engine.rs`). The memory limit becomes a value of each gadget.

An ADR amends ADR 112, which sets the 256 MiB. The manifest page of torchsnap-docs gets the key.

## Decisions

- Decided 2026-12-31: yes, with a cap of 1 GiB, built once a gadget needs it.

## Revisit when

A gadget runs into the limit and cannot do the work in smaller parts.
