---
title: "Add gallery stories for the console header, masked and selected fields and focus states"
kind: chore
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, testing]
---
# Add gallery stories for the console header, masked and selected fields and focus states

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S1-6, at `542da996`). Several torchsnap-ui components the app ships have no gallery story, so no reference image catches a paint regression in them.

## Scope

No story for: `ColumnHeader`/`ColumnLayout` (the console's resizable header, `columns.rs` is about 900 lines; used in `windows/console/mod.rs` around line 32 and `rows.rs` around line 19), the masked TextField (`settings/page_view.rs` around line 209 `set_masked`), a TextField with a selection or an IME composition underline, the variable-height VirtualList (console log) with its scrollbar thumb, and the keyboard-focus ring of Button, Switch and Checkbox (only "Text field focused" exists). About 100 stories exist in `crates/torchsnap-ui/src/gallery/`. Layout probes and ring-pixel unit tests cover geometry for some of these; colour and paint are not covered.

## Done when

Stories exist for: column header (default, and sorted or resizing if those states exist), masked field with text, field with a selection, variable-height list with a visible scrollbar, and focus-ring states of Button, Switch and Checkbox (hover only if the harness can force it). References are generated with `just test-visual-update` and reviewed; `no_reference_is_left_without_a_story` keeps them in step.
## Decisions

- 2026-11-17, Jakob (asqr 01M7MZ2YXKXR9BXG2KQDMTWQMB), chosen from rendered variants (rewrite logbook `plans/design-renders/2026-11-17/mono/`, options and facts in `plans/mono-font-options.md`): Geist Mono 1.9.0 (released 2026-10-30, OFL 1.1, https://github.com/vercel/geist-font/releases/tag/v1.9.0), embedded like Inter with Regular, SemiBold, Italic and SemiBold Italic (609 KB). The sketch harness that rendered it is on branch `rw-monorender` (not for merging).

- 2026-11-17, Jakob (asqr 01M7MW23XB58PFY4SH2NSFPKVK): prioritised among the work that makes later regressions less likely; it follows the embedded monospace font (01M7MPP9AJ3S) so the new references use it.

