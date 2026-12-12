---
title: "Show the source app icon for clipboard entries"
kind: feature
component: gadgets
status: needs-discussion
---
# Show the source app icon for clipboard entries

The clipboard history list shows an icon per entry that reflects the content type (text, image, file and so on), not the app the content came from. Jakob asked on 2026-12-12 to record and use the source app.

## What the platform gives

`ClipboardOrigin::current()` of `torchsnap-platform` answers `ContentOrigin::source_app`: on macOS the bundle identifier the writing app put into the nspasteboard.org type `org.nspasteboard.source` (`crates/torchsnap-platform/src/macos/clipboard_origin.rs`). That is an opt-in convention and most apps do not set it.

## Open questions

- Whether the frontmost app at the time of the change is a fallback (`NSWorkspace.frontmostApplication` on macOS). It is racy, as the frontmost app may not be the one that wrote the clipboard, and it needs a platform method of its own.
- Whether the search finds entries by their source app, and whether the view shows its name as well as its icon.

## Implementation outline

- The gadget's port `ClipboardOrigin` (`crates/torchsnap-builtin-gadgets/src/ports/clipboard.rs`) passes the source app on; the watcher (`WatcherHandler` in `crates/torchsnap-builtin-gadgets/src/clipboard/watcher.rs`) reads it with the self-written and sensitive checks it makes already.
- Store the bundle identifier with the entry in the clipboard's `SqlStorage` database (a migration after `MIGRATION_001` in `schema.rs`).
- Show it with the `Icon::AppIcon(bundle_id)` variant of the ui kit (`gadgets/ui-kit/src/icon.rs`, ADR 0014), which the host resolves to the app's icon through the icon cache. The row's icon is chosen in `crates/torchsnap-builtin-gadgets/src/clipboard/view.rs` (`format_icon`).
- Fall back to the content-type icon when no source app is known.
