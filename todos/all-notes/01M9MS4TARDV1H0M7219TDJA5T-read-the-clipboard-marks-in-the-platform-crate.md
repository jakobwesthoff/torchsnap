---
title: "Read the clipboard marks in the platform crate"
kind: refactor
component: platform
horizon: next
origin: discussion
tags: [macos, api-design]
---
# Read the clipboard marks in the platform crate

The app adapter `PasteboardMarks` (`crates/torchsnap-app/src/adapters/system.rs`) knows the macOS pasteboard types that mark clipboard content, `org.nspasteboard.ConcealedType` and Torchsnap's own `app.torchsnap.clipboard-self-write`, and asks the platform's `Clipboard::has_type` for each. Which types mean what is system knowledge and belongs in `torchsnap-platform`. Found on 2026-12-12 in the sweep for platform code outside the platform crate.

## Decisions (Jakob, 2026-12-12)

- A platform trait of its own, `ClipboardOrigin`, split from `Clipboard`, which keeps `write_text` only; `has_type` goes.
- `ClipboardOrigin::current()` answers a snapshot `ContentOrigin` with what the system says about the content now on the clipboard: `own_write`, `concealed`, `transient`, `auto_generated` (the nspasteboard.org marks) and `source_app` (`org.nspasteboard.source`, where the writing app sets it). `own_write_type()` names the type Torchsnap writes along with a paste.
- macOS fills every field. The clipboard gadget keeps skipping only its own writes and concealed content; using transient, auto-generated and the source app are todos of their own.
- Port and adapter as for the system actions: the gadget's port `ClipboardOrigin` stays, the app's adapter maps it onto the platform trait.
