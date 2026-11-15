---
title: "Declare gadget settings in the manifest and migrate the bundled gadgets"
kind: feature
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Declare gadget settings in the manifest and migrate the bundled gadgets

Gadget settings pages were React panels in each gadget's frontend. Without custom views Jakob wants gadgets to declare their settings simply and the host to render consistent, good-looking generic forms: a full declarative schema with fields, actions and stats, living in the manifest (round 4, 2026-11-15), the three bundled gadgets migrated, an unknown item type rejecting the manifest with a clear error (this replaces the earlier "skip with a warning"). The manifest syntax is a public format gadget authors write against, so it gets an ADR (0077) before code. The model, syntax, validation and renderer are specified in ARCH section 8; LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo.

## Scope

- S0 model and manifest schema in core (Opus): `core/src/settings/page.rs` (`SettingsPage`, `Section`, `Item` with toggle, slider, number, text, choice, shortcut, stats, action, note; `enabled_when` as a list of conditions with `is` or `is-not`; `ValueFormat` with unit, plural and fixed labels; `Link` http or https only) and `[[settings-page.section]]` parsing in `core/src/wasm/manifest/` with the validation of ARCH 8.3: every `key` exists in `[settings]` and appears once, default type fits, `min <= default <= max`, `step > 0`, choice default is an option, `enabled-when.key` exists with exactly one of `is` and `is-not`, `message` non-empty, `link.url` http or https; a `shortcut` item names a shortcut id that exists in the manifest's `[shortcuts]` (ledger S4; the earlier "key starts with `shortcut.`" rule is replaced). Messages name section and item. A `Gadget` trait method returns an optional page. Doc note about a later minimum-host-version field for newer item types. The host also validates values (a slider cannot write outside its range, a wrong-typed stored value reads as the default).
- C1 native gadget metadata in core: label, description and icon of the native gadgets (today only in TypeScript, `src/gadgets/registry.ts`) move next to each native gadget; the commands and system-commands gadgets stay excluded as today; a test per gadget that the strings equal today's.
- S2 page renderer: `windows/settings/page_view.rs`, `PageSource`, `sources/{host,gadget}.rs`, every item type; `enabled-when` evaluated on every render; stats load on appearance, after every action and on refresh with old rows kept and inline failure; actions disable their button while running, show an inline error or a fading message; `secret` masks; the page view owns its tasks so leaving cancels them. Write timing: toggle and choice on change, slider on release or key step, text and number as a draft written on Enter, blur or page leave with an inline invalid note and Escape restoring. Values go through `SettingsModel` (`gadgets.<id>.<key>`), stats and actions through the existing gadget message channel with a reserved name prefix and a 10 s timeout, no WIT change (round 4: left to the lead).
- S4 host pages as data and `MaintenanceModel`: Appearance (four mascot switches with `enabled_when`, `mascotMode` as one three-way choice Off, Full, Sidekick, decided by Claude for review), Frecency (switch, stats with per-gadget counts and the oldest event as relative age, clear with confirm), Website Metadata (retention slider 1 to 90 days, stats with byte sizes, clear with confirm) as `SettingsPage` values; `MaintenancePort`, adapter, fake, model; age and byte formatters.
- S7 gadget pages and migrations: the gadget page (header, enable switch, failure note, then the declared page); calculator and bangs get `[[settings-page.section]]` in their manifests and answer `settings_*` messages beside the old `stats`, `clear_history`, `refresh` (kept until removal so the Tauri build on the branch works); the native clipboard manager returns its page from the `Gadget` trait (shortcut `open-clipboard`, toggle `bringToFrontOnPaste`, slider `retentionDays` 1 to 365 with "1 year", stats, destructive action with confirm). Dynamic lists with per-row actions (ZeroTier's remembered networks) and anything a gadget draws itself are out of the schema.
- Doc notes: `gadget-settings-schema` (full syntax and message shapes), `gadget-settings-forms`, `settings-pages-gadgets`, `settings-pages-appearance`, `settings-pages-frecency`, `settings-pages-website-metadata`; the public manifest docs change later through doc todos.

## Done when

One test per validation rule with a message naming section and item; the calculator page of ARCH 8.2 parses; an unknown item type is rejected; one view test per renderer behaviour over fake sources; each migrated page shows today's controls; the clipboard shortcut item registers and shows problems; formatter tables. S0 and C1 are core-only and can start in parallel with the settings shell; the renderer needs the shell and the component library (slider, select, text field).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the Settings window shell, General page and shortcut section](01M7G9BFJKGHD93NKP5R083CDV-build-the-settings-window-shell-general-page-and-shortcut-section.md)
