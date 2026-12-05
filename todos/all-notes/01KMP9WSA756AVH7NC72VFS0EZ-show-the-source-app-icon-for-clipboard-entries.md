---
title: "Show the source app icon for clipboard entries"
kind: feature
component: gadgets
horizon: someday
---
# Show the source app icon for clipboard entries

The clipboard history list shows an icon per entry, but for the initial
implementation it reflects the content type (text, image, file and so on)
instead of the app the content came from. Showing the source app's icon
needs platform-specific code outside `clipboard-rs`, which is why it is
deferred.

## Why deferred

Reliable source app identification on macOS requires platform-specific
code outside `clipboard-rs`:

- `org.nspasteboard.source` is an opt-in convention. Most apps do not
  set it. `clipboard-rs` can read it via `get_buffer()` when present,
  but it is unreliable.
- The reliable approach is capturing `NSWorkspace.frontmostApplication`
  at clipboard-change time, then resolving the bundle ID to an app
  icon. This is racy (the frontmost app may not be the one that wrote
  the clipboard) and entirely macOS-specific.
- Needs a platform abstraction trait (similar to `AppDiscovery`) since
  source app identification works differently on each OS.

## Future implementation

- On clipboard change, capture the frontmost app's bundle ID via
  `NSWorkspace.shared.frontmostApplication.bundleIdentifier`, through a
  new method on the `ClipboardPlatform` trait
  (`crates/torchsnap-builtin-gadgets/src/platform/clipboard.rs`), which the watcher
  (`WatcherHandler` in `crates/torchsnap-builtin-gadgets/src/clipboard/watcher.rs`) already calls for
  the self-written and sensitive checks.
- Store the bundle ID with the entry in the clipboard's `SqlStorage`
  database (a migration after `MIGRATION_001` in `schema.rs`).
- Show it with the `EntryIcon::AppIcon(bundle_id)` variant
  (`crates/torchsnap-host-api/src/commands/types.rs`, ADR 0014), which the
  host already resolves to the app's icon through the icon cache; no
  path resolution or icon extraction of its own is needed.
- Fall back to the content-type icon when no bundle ID was captured.

## Current state

The Tauri build showed a heroicon per content type in the history list
(text, image, files, rich text, URL). In the GPUI rewrite the clipboard
history view does not exist until step U5 of the gadget API plan
migrates it; its rows then choose the icons, and this todo extends that
choice. Checked at base `58eff3b4` on 2026-11-20.

## Revisit when

No trigger known; reconsider at the next sweep.
