---
title: "Let the clipboard history's settings choose which marked content it keeps"
kind: feature
component: gadgets
status: needs-discussion
origin: discussion
tags: [privacy, config]
---
# Let the clipboard history's settings choose which marked content it keeps

The clipboard gadget decides in code which content stays out of its history: Torchsnap's own pastes and content an app marked as concealed (`crates/torchsnap-builtin-gadgets/src/clipboard/watcher.rs`). Jakob raised on 2026-12-12 whether the gadget's settings page should let the user choose per mark whether such content is recorded: concealed, transient and auto-generated, as `ContentOrigin` of `torchsnap-platform` reports them.

## Open questions

- Which marks get a setting, and their defaults. Concealed content stays out by default in any case.
- Whether Torchsnap's own pastes stay fixed: recording them would duplicate every paste from the history.
- Where the settings sit on the gadget's settings page (`crates/torchsnap-builtin-gadgets/src/clipboard/settings_page.rs`).

## Relations

- Relates to: [Decide whether the clipboard history leaves out transient content](01M9MS90HPZWGG20DNVF652TT1-decide-whether-the-clipboard-history-leaves-out-transient-content.md)
- Relates to: [Show the source app icon for clipboard entries](01KMP9WSA756AVH7NC72VFS0EZ-show-the-source-app-icon-for-clipboard-entries.md)
