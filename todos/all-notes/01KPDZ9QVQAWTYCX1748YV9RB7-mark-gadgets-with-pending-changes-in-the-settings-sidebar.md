---
title: "Mark gadgets with pending changes in the Settings sidebar"
kind: improvement
component: ui
tags: [ux]
---
# Mark gadgets with pending changes in the Settings sidebar

The Gadgets page in Settings shows installs, updates and uninstalls that wait for a restart. Those rows are dimmed, carry a note such as "Removed on restart" (`crates/torchsnap-app/src/windows/settings/pages/gadgets.rs`, from the pending changes of the install model). The sidebar does not reflect this: a gadget that is removed on restart still has its settings entry under "Gadgets", looking like any other.

## Proposal

Mute the sidebar entry of a gadget with a pending uninstall, so its settings read as inert until the restart. `SidebarItem` (`crates/torchsnap-ui/src/layout/sidebar.rs`) has no muted or disabled variant yet, so add one that draws the label in the muted text colour of the palette. Shared control states go through the traits of `crates/torchsnap-ui/src/traits.rs` (`SidebarItem` implements `Selectable` only), so a disabled-looking item would implement `Disableable`; a muted item that still opens its page needs a state of its own, which the open question below decides. The settings window has to pass the pending state to the sidebar, which needs the pending changes as well. The Gadgets page already has the rule to reuse: `is_dimmed` in `pages/gadgets.rs` dims every pending change except a replace (an updated gadget keeps running until the restart), and `switch_disabled` in `gadget_state.rs` locks the switch of a gadget removed on restart (read 2026-11-20).

## Open questions

- Whether the entry should still open the gadget's settings.

## Relations

- Relates to: [Install, uninstall and reload gadgets without an app restart](01KPDSVJ5AT6AGXST1JVA5EEVA-install-uninstall-and-reload-gadgets-without-an-app-restart.md), the same pending state without a restart, tracked separately.
