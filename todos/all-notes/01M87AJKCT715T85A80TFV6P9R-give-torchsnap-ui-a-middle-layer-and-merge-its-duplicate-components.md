---
title: "Give torchsnap-ui a middle layer and merge its duplicate components"
kind: refactor
component: ui
origin: review
tags: [gpui-rewrite]
---
# Give torchsnap-ui a middle layer and merge its duplicate components

The code size review of 2026-11-24 found that the windows already
compose torchsnap-ui components and keep their state in models, but a
middle layer is missing, so windows hand-build the same things: about
17 % of the window lines are hand-built element code (welcome 33 %,
console 15 %, update 16 %, settings 14 %). Jakob agreed to build it in
the next round (2026-11-24).

## Goal

- **A text component** for the type scale: 81 hand-built triples of
  size, line height and colour exist, while the seven `Metrics.text_*`
  tokens are barely used. Text only, not a general style kit. Once it
  exists, a test enforces the type scale.
- **Flex helpers** (`v_flex`, `h_flex`).
- **`SwitchRow`**, a settings row with a switch; welcome's `choice`
  duplicates `Row`.
- **`PermissionList`**: the permission list exists twice,
  `crates/torchsnap-app/src/windows/settings/install/modal.rs`
  (`group_block`, around line 286) and
  `crates/torchsnap-app/src/windows/settings/pages/gadgets.rs`
  (`permission_list`, around line 652).
- **`SettingsPage`**, the frame of a settings page.
- **Merge duplicates:** the console's hint strip into `HintBar` (it
  needs several key combos), `ListIcon` into `Icon`, `Tag` and
  `Badge`, `tab_stop_button` and `interactive`.
- **Delete `Checkbox`**: no production caller (only the gallery, the
  trait list in `traits.rs` and its own tests).

Order by value per effort: text component, flex helpers, `SwitchRow`,
`PermissionList`, `Icon`, `HintBar`, `Badge`, `SettingsPage`, all
small. Screens must look the same afterwards: the visual references are
the acceptance check, and a changed reference needs a reason.

Full report: the components size review attached to the plan todo
(`size-review-components-2026-11-24.md`).

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
