---
title: "Add a settings write to the WIT settings interface"
kind: feature
component: gadget-host
tags: [api-design]
---
# Add a settings write to the WIT settings interface

The WIT `settings` interface only has `get`, so WASM gadgets cannot write settings programmatically (the `settings` interface of the `torchsnap:host` package, `gadgets/gadget-sdk/wit/deps/host/host.wit`; still only `get` on R3's branch `rw-r3async`, 2026-11-20, and no gadget effect writes a setting either). Writes come from the GPUI settings window, which goes through the host settings store in `crates/torchsnap-base/src/settings/store.rs`. This todo adds `set: func(key: string, value: string)` to the `settings` interface, so gadgets can update their own settings from the backend.

The host already scopes reads to `gadgets.<id>.*`, and the same scoping applies to writes.

Use cases:
- A gadget that stores state in settings rather than SQL (lightweight counters, tokens refreshed by a background task).
- A gadget that configures itself on first enable and persists the result.

The settings-changed event pipeline (the slot's `CoalescingDispatcher`, then `WasmGadgetBridge::setting_changed`, which since R3 queues an `Event::Setting` that reaches the guest as `setting-changed` in `gadget-events.update`) should fire for programmatic writes the same way it does for writes from the settings window, so the settings window stays in sync. A gadget then hears of its own write; the docs have to say so, or the host skips the echo to the writer.

Since ADR 0026 the import belongs to the `torchsnap:host` package, so adding `set` is a minor of that package (lockstep with the gadgets before step U7 of the GPUI rewrite).
