---
title: "Decide whether Torchsnap offers a Dock icon that opens the launcher"
kind: investigation
component: platform
status: needs-discussion
origin: discussion
tags: [gpui-rewrite, macos, ux]
---
# Decide whether Torchsnap offers a Dock icon that opens the launcher

Jakob's question (asqr 2026-11-18): should there be a setting that keeps Torchsnap in the Dock, with a click on the Dock icon opening the launcher? Today the app is an Accessory app (no Dock icon, no Cmd-Tab entry) and becomes Regular only for 100 ms at start so tiling window managers attach to its windows (`crates/torchsnap-app/src/platform.rs`, `announce_to_window_managers`).

## Lead's view (2026-11-18)

Worth offering as an opt-in, off by default. The parts exist or are small: `set_regular_activation` switches the policy at runtime, a Dock click arrives as the application's reopen event and would open the launcher, and the setting lives on the General page. With the option on, the start-up Regular phase becomes unnecessary. Open points for Jakob: default off, wording of the setting, whether Cmd-Tab should then also show Torchsnap (it does for a Regular app), and what the Dock menu offers.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
