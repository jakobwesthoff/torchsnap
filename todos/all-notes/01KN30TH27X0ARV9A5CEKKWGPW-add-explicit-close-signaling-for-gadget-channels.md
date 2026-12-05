---
title: "Add explicit close signaling for gadget channels"
kind: feature
component: gadget-host
status: blocked
---
# Add explicit close signaling for gadget channels

A gadget that streams values through a `MessageSink` learns that the receiver is gone only when its next `send()` fails. There is no explicit close signal, so a gadget can keep state for a receiver that no longer exists. No GPUI window opens a gadget channel today: the app passes a `DiscardSink` to `GadgetHost::handle_message` (`crates/torchsnap-app/src/adapters/gadgets.rs`), because gadget views are out of scope until their UI is designed (ADR 0078). The protocol below is what the design has to decide on.

## Problem

`Gadget::handle_message` (`crates/torchsnap-core/src/gadgets/mod.rs`) receives a `MessageSink` (`crates/torchsnap-core/src/sinks.rs`) and may keep it to push later updates. Nothing tells the gadget that the receiver went away. Lazy cleanup on a failed `send()` works, but it leaves a sink around until the next push, and a gadget that pushes rarely holds it for a long time.

The first case was the clipboard gadget's channel accumulation, fixed with the single-channel `ActiveQuery` in `crates/torchsnap-core/src/gadgets/clipboard/storage.rs`. This todo covers the general protocol.

## Proposal

1. **Automatic close signaling.** When the receiving side of a channel ends (a view closes), the host sends a framework-level `"close"` or `"unsubscribe"` message, so the gadget cleans up eagerly instead of waiting for a failed `send()`.
2. **Host integration.** `handle_message`, or a wrapper around it, intercepts the close message and tears the channel down generically, so individual gadgets need no cleanup logic of their own.
3. **UI side.** Whatever replaces gadget views owns one unit that opens a channel, dispatches messages and closes the channel when the view goes away. That belongs to the gadget UI design.

## Open questions

- Is the close signal a dedicated host call or a reserved `method` string (for example `"__close"`) on `handle_message`?

## Relations

- Depends on: [Decide how gadgets provide UI without a WebView](01M7G96Y9FAEZ0CXSZ261GQ37P-decide-how-gadgets-provide-ui-without-a-webview.md)
