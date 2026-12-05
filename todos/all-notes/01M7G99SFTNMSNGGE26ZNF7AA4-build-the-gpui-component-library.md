---
title: "Build the GPUI component library"
kind: feature
component: frontend
status: blocked
origin: discussion
tags: [gpui-rewrite, ux, accessibility]
---
# Build the GPUI component library

The shared controls, layout, overlays, text field, scrolling, shortcut recorder and Markdown view that every GPUI window is built from, in `torchsnap-ui`. Components are controlled (state in, events out) and know nothing about Torchsnap (ARCH D9, section 7). Jakob's rule D10: build ourselves, read GPUI Kit and GPUI examples as templates; copying a small Apache-2.0 piece only when it saves massive time, with a source and licence comment, a THIRD-PARTY-NOTICES entry and a mention in the report. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo.

## Scope

Packages of PKG sections 4.4 and 4.5 (ids as there), each with the contract of ARCH 7.1 and the tests of ARCH 9.2 (items 1 to 8: behaviour, keyboard, focus, a11y role and label, light and dark, reduced motion, leak) and gallery stories:

- F2b fonts, icons, resources (ADR 0076): Inter instances embedded with `include_bytes!` behind an `AssetSource` in every window (no system font), Heroicons embedded replacing the per-render `exists()` check, the platform `Resources` locator (bundle `Contents/Resources`, an environment override, the checkout only under `cfg(debug_assertions)`, never `CARGO_MANIFEST_DIR` in release). A release build reads no path under the checkout (test with a fake bundle layout). Every Heroicon name a bundled manifest uses resolves. Favicon icons come from core's `FaviconStore`; the full icon-source set (Heroicon, emoji, archive WebP or SVG, data) is tested once in the shared icon component.
- F3a base controls (ADR 0085, accessibility best effort): `Button`, `ConfirmButton`, `CopyButton`, `Switch`, `Checkbox`, `SegmentedControl`, `ProgressBar`, `KeyCap`, `ShortcutKeys`, `Icon`, `Badge`, `Tag`, `FilterPill`. No selectable text anywhere; `CopyButton` is the answer.
- F3b layout and chrome: `Section`, `Row` (a click on the label toggles the control), `StatRow`, `Banner`, `Sidebar`, `WindowChrome`, `Tooltip` (clamped to the window), `Disclosure`, `DropZone` (simulated `ExternalPaths` drop), the `ui` actions `FocusNext`, `FocusPrev`, `Confirm`, `Cancel` and the focus-ring helper.
- F4 text field (Opus, the most bug-prone component): `editor_state.rs` without GPUI and `text_field.rs`, IME marked ranges, UTF-16 conversion, grapheme clusters, word moves, Shift selection, undo and redo with grouping, `has_selection` key context, five readline Ctrl bindings with a table test; the launcher input is rebuilt on it with the existing input tests unchanged.
- F5 scrolling: `ScrollSource`, `Scrollbar`, `ScrollView`, `VirtualList` in both modes, scroll maths in a GPUI-free test table, follow-tail and "rows arrived while scrolled up" view tests, a stress story from probe PB5's setup (10,000 wrapped rows, 200 appended per second).
- U1 `Slider` (drag with capture, track click, arrows, Home and End, step, `ValueFormat`, writes coalesce while dragging); U2 `Popover` (`deferred(anchored(..))`, flips inside the window) and `Select` single and multi; U3 `Modal` and `FocusTrap` (`occlude()`, Tab kept inside, Escape cancels, the primary action focused on open).
- U4 `ShortcutRecorder`: a GPUI-free combo module with a test matrix and a round trip through `HotKey::from_str`; the entity uses `intercept_keystrokes`, the platform key capture and hotkey pause passed as parameters (the ui crate does not know the platform crate); commit on key up or on the next modifier change (so Cmd chords work), a modifier preview, rejection hints, Escape cancels; the strings of the React `ShortcutRecorder.tsx` are reproduced exactly (Ctrl, Alt or Cmd plus a key, F-keys alone, Shift alone rejected, system combos are not errors).
- U5 `MarkdownView` for release notes: `markdown/parse.rs` on `comrak` into an own block model, dropping HTML and images, keeping only `http` and `https` links, `markdown/view.rs` with clickable links through `open_url`. Security tests (script links, data URLs, raw HTML, images, nested lists, code blocks); the release notes of the last five `CHANGELOG.md` sections render without loss. Patine itself does not fit (wrapped lines, no link targets).
- Doc notes: `component-set-and-focus`, `text-editing`, `fonts-and-icons`, `theme-follows-os`, `release-notes-markdown-subset`.

## Done when

Each component meets ARCH 9.2 per its row; `just test-visual` references exist for the gallery in light and dark; the launcher input tests pass on the new text field; a popover near each window edge stays inside the window; the shortcut matrix passes. Person-deferred: a real Finder drop on `DropZone` is tried in the install step.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the four-crate skeleton and test gates for the GPUI app](01M7G96Y6PP01KB41FF0W9BCY2-build-the-four-crate-skeleton-and-test-gates-for-the-gpui-app.md)
