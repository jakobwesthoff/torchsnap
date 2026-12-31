---
title: "Let the clipboard history's settings choose which marked content it keeps"
kind: feature
component: gadgets
status: needs-discussion
origin: discussion
tags: [privacy, config]
---
# Let the clipboard history's settings choose which marked content it keeps

The clipboard history records every copy the gadget gets, except one that is only a part of the newest entry. Torchsnap's own pastes and content an app marked as concealed never reach a gadget: the clipboard watch reads neither (`reads_content` in `crates/torchsnap-clipboard/src/marks.rs`) and `ClipboardWatchService` drops both (`crates/torchsnap-gadget-services/src/clipboard_watch.rs`), as ADR 120 decides. Jakob raised on 2026-12-12 whether the gadget's settings page should let the user choose per mark whether such content is recorded: concealed, transient and auto-generated. Each copy the gadget takes says whether it is transient or auto-generated (`clipboard-change` in `gadgets/gadget-sdk/wit/deps/host/host.wit`), and the gadget reads neither mark. Transient and auto-generated content is recorded today, which Jakob decided on 2026-12-14.

## Open questions

- Which marks get a setting, and their defaults. Concealed content stays out by default in any case. A setting for it changes what the watch hands to gadgets, so it needs an ADR that amends ADR 120, while the other two need only the gadget.
- Whether Torchsnap's own pastes stay fixed: recording them would duplicate every paste from the history.
- Where the settings sit on the gadget's settings page (`gadgets/app-torchsnap-clipboard-manager/manifest.toml`).

## Relations

- Relates to: [Show the source app icon for clipboard entries](01KMP9WSA756AVH7NC72VFS0EZ-show-the-source-app-icon-for-clipboard-entries.md)
