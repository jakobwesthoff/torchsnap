---
title: "Harden torchsnap-ui as Torchsnap's component crate"
kind: refactor
component: ui
horizon: next
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Harden torchsnap-ui as Torchsnap's component crate

Jakob asked on 2026-11-16 whether Torchsnap should have a crate for all reusable components, with a clean abstraction and reuse within Torchsnap and maybe later in other projects. `crates/torchsnap-ui` already is that crate (21.4k lines, 548 tests, 80 gallery stories, no `torchsnap-*` dependency, enforced by `crates/torchsnap-app/tests/architecture.rs`; ADR 0073, 0076). The facts, with file:line evidence, are in the logbook file `plans/ui-crate-analysis.md` of the GPUI rewrite (`~/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`, 2026-11-16). He decided (asqr 01M7JD518MEET36WB7XAWT7467) to harden the crate for Torchsnap's own sake now and to add seams that only serve other projects (icon and font injection, per-platform keymaps, renaming, gallery behind a feature) only when a second consumer exists, because extracting the crate later is a path move, not a rewrite, and every other app would be bound to Torchsnap's GPUI git pin and macOS. Start after the packages rw-console and rw-settingsfix are merged (they touch the same crate).

## Scope (Jakob's selection)

1. **One key vocabulary.** Replace `KeyBindingPill` (`crates/torchsnap-app/src/shared/launcher_parts/key_binding_pill.rs`) by `ShortcutKeys`/`KeyCap` from ui (the pill also gains accessibility), and merge the three key tables (glyph and spoken name: `controls/key_cap.rs`, `controls/shortcut_combo.rs` `key_label`, app `shared/launcher_parts/slots.rs` `KeyCombo`) into one in ui; the launcher's action slots stay in the app. The unreadable ⇞/⇟ came from one of these tables ([Replace the unreadable Page Up and Page Down key caps](01M7JC1XB7E0R6D6CV7270JJRS-replace-the-unreadable-page-up-and-page-down-key-caps.md)).
2. **Theme tokens.** Move app-only tokens out of `theme/colors.rs` (`log_*` for the console, `card_*`, sidebar shadow, search placeholder) into app-owned tokens, and make `Theme` installable from outside (today `Theme::new` at `theme/mod.rs:61` is private and builds Torchsnap's palette); keep `theme::palette(cx)` so the 63 ui call sites stay unchanged.
3. **Small generics into ui.** `Card` (app `shared/launcher_parts/card.rs`, needs elevation tokens), `highlight_ranges` (`result_row.rs`), reuse ui `Banner` for `LauncherNotice` and ui `Tag` for the install modal's own `tag()` (`windows/settings/install/modal.rs`), `note_under` (`page_view.rs`), the error box with `CopyButton` (`windows/update/body.rs` `failed_view`), one test-selector helper in `ui::test_support` instead of three copies.
4. **Image decoding and a bounded `IconCache`** from app `shared/launcher_parts/icons.rs` into ui (GPUI's own image caches never evict, `icons.rs:5-10`).
5. **ShortcutRecorder strings as parameters**: the hint texts (`shortcut_combo.rs`, `HINT_IDLE`, `HINT_REJECTED`) and the accessible names ("Change shortcut: ...", "Cancel shortcut recording" in `shortcut_recorder.rs`), as the crate's own rule in `lib.rs` demands.
6. **Boundary guards** in `architecture.rs`: no Torchsnap words or strings in ui source outside the gallery and tests, the app's `shared/` imports no `crate::ports` or `crate::models`, raw `text_size`/`rounded` pixel literals outside the metrics are reported (39 today).
7. **ListRow, SearchRow, HintBar.** Make the launcher's result row, search row and footer hint bar generic ui components (slot types separated from drawing), each with gallery stories and references; the launcher keeps its domain wiring.

Every moved part gets gallery stories and visual references where it draws (the console's missing references were why its wrapping timestamp went unnoticed).

## Not in scope

Behaviour traits (separate todo), icon and font seams, per-platform `TextField` keymaps, renaming the crate, feature-gating the gallery.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
