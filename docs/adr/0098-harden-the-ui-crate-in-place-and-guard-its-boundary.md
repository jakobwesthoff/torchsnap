# 98. Harden the ui crate in place and guard its boundary

Date: 2026-11-17

## Status

Accepted

Amends [73. Build the UI in GPUI and split the host into four crates without Tauri](0073-build-the-ui-in-gpui-and-split-the-host-into-four-crates-without-tauri.md)

## Context

Jakob asked whether Torchsnap should have a crate for its reusable
components. `torchsnap-ui` already is one: it imports no other Torchsnap
crate (ADR 73). He decided on 2026-11-16 to harden it in place for
Torchsnap's own sake now, and to add seams that only another project
needs (icon and font injection, per-platform keymaps, a rename, the
gallery behind a feature) when a second consumer exists, since moving the
crate later is a path move. Several generic parts still sat in the app,
three tables named keys, and the theme could not be replaced from
outside.

## Decision

- Keys have one vocabulary in `torchsnap_ui::keys`. A key is named by the
  accelerator (W3C code) name the platform's key capture produces. Caps,
  spoken names, accelerator strings and GPUI keystrokes derive from that
  name, the keystroke through an explicit table because GPUI names
  punctuation by its character. `KeyBindingPill` is gone; the launcher
  draws `ShortcutKeys`. Punctuation keys show their character on a cap.
- `Theme::install(ThemeSet, cx)` replaces the colours of both
  appearances. `ThemeSet` holds colours only; metrics and fonts stay the
  standard ones. Colours that only the app uses (the console's log levels
  and gadget dots) live in the app's `tokens.rs`, which the colour scan
  exempts. The ui crate's card tokens are generic `elevation_*` tokens.
  The sidebar shadow tokens had no reader and are removed.
- Generic parts moved from the app into ui with gallery stories and
  references: `Card`, `highlight_ranges`, a filled `Tag`, `RowNote`,
  `ErrorDetails`, `selectable`, and image decoding with a bounded
  `ImageCache` (`torchsnap_ui::image`, on `gpui::ImageFormat`). The
  launcher keeps its domain wiring, and the ports keep their own icon
  types.
- `ShortcutRecorder` takes a `RecorderText` for every string it shows or
  speaks. The key names of a spoken combination stay English in
  `torchsnap_ui::keys`.
- `tests/architecture.rs` checks the boundary: the ui crate names none of
  the words Torchsnap, gadget, launcher, React and Tailwind outside its
  gallery, test support, theme, `lib.rs`, `assets.rs` and test modules;
  `src/shared` names `crate::ports` or `crate::models` only in listed
  files, each with a reason, and the list may only shrink; `src/ports`
  names neither `torchsnap_ui` nor `gpui`; the app's windows and shared
  components hold at most 60 raw `text_size(px(<number>))` and
  `rounded(px(<number>))` sites, and the ceiling may only go down.
- The launcher's notice stays its own component: `Banner` is a rounded,
  tinted box that wraps its message, and the notice is a flat bar of one
  truncated line with two buttons, so reusing `Banner` changes the
  launcher's look.

## Consequences

- One place to change a key name, glyph or spoken name, and the launcher
  hint strip, the console strip and the recorder agree.
- The settings recorder shows `,` instead of `Comma` for punctuation
  keys.
- A host can install other colours; the ui crate's own components read the
  installed colours through `theme::palette`.
- The `image` crate with its WebP, ICO, JPEG and GIF decoders and
  `smallvec` are dependencies of `torchsnap-ui` (the app already had
  them).
- Boundary drift shows up as a failing test instead of in review.
  Allowlists and the size ceiling record today's exceptions.
