---
title: "Show the source app icon for clipboard entries"
kind: feature
component: gadgets
status: needs-discussion
---
# Show the source app icon for clipboard entries

The clipboard history list shows an icon per entry that reflects the content type (text, image, file and so on), not the app the content came from. Jakob asked on 2026-12-12 to record and use the source app.

## What the history has

Each copy the gadget takes carries `source-app` (`clipboard-change` in `gadgets/gadget-sdk/wit/deps/host/host.wit`): on macOS the bundle identifier the writing app put into the nspasteboard.org type `org.nspasteboard.source`. That is an opt-in convention and most apps do not set it. On Linux it is always none, as neither X11 nor data-control names the app.

The history stores the value in the column `source_app` of `clipboard_entries` (`gadgets/app-torchsnap-clipboard-manager/migrations/001_init.sql`); a repeated copy replaces it. Nothing reads the column yet.

## Open questions

- Whether the frontmost app at the time of the change is a fallback (`NSWorkspace.frontmostApplication` on macOS). It is racy, as the frontmost app may not be the one that wrote the clipboard, and only the host can ask for it.
- Whether the search finds entries by their source app, and whether the view shows its name as well as its icon.

## Implementation outline

- `list_entries` and `entry` (`gadgets/app-torchsnap-clipboard-manager/src/history.rs`) select the column.
- Show it with the `Icon::App(bundle_id)` variant of the ui kit (`gadgets/ui-kit/src/icon.rs`, ADR 0014), which the host resolves to the app's icon through the icon cache. It needs the `app-icons` permission in the gadget's manifest. The row's icon is chosen in `gadgets/app-torchsnap-clipboard-manager/src/view.rs` (`format_icon`).
- Fall back to the content-type icon when no source app is known.
