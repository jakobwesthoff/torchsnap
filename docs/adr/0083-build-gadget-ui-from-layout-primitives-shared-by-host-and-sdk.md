# 83. Build gadget UI from layout primitives shared by host and SDK

Date: 2026-11-27

## Status

Accepted

## Context

A gadget can show UI of its own, for example the calculator its history or
the emoji picker its grid of emoji. Most of it appears in the launcher, some
on the gadget's page in Settings. The code of a gadget is untrusted (ADR
39), and gadgets from other people should be able to have a UI as well.

If a gadget painted its own pixels or received the keys, it could imitate
the launcher, for example with a fake password prompt. So the host, the part
of Torchsnap that runs the gadgets, has to draw the UI, and the gadget can
only describe it.

The description needs a vocabulary. With finished parts such as "a list with
a detail beside it", a gadget could not build a layout that none of them
offers, and the host would need rules for how the parts combine.

## Decision

**A gadget describes its UI as a tree of layout primitives, and the host
draws it.** A primitive is a small building block. A `div` arranges what is
in it, a `text` or an `icon` shows something, and an `actionable` makes its
content one entry that the user can select and run. The specification
`docs/spec/gadget-ui.md` describes all of them.

**A primitive has no special rules.** Each does what one expects, and an
author can set everything that changes this. The layout is flexbox as in
CSS, with the same defaults. What would otherwise be a rule of the host,
such as how small a part may get, is a value the author sets.

**Host and gadgets share the components.** A component is a function that
returns a tree of primitives, such as a list entry, a button or a dialog.
The components live in the crate `torchsnap-ui-kit` (`gadgets/ui-kit`). It
does not depend on GPUI, the UI framework of the app, so gadgets can use it
too. The launcher draws its own result rows and its confirmation dialog with
these components and the same renderer, so they look the same as in a
gadget.

**A gadget picks its look from tokens.** A token is a name or a step that
the host maps to its theme, for example the text size `base` or the colour
`text_muted`. A gadget can't name a colour value or a font of its own.

**The host keeps everything a gadget could deceive the user with:**

- It handles all keys, the focus, the selection and scrolling. A gadget
  learns what the user did, but never sees a key press.
- It alone draws the search field and the footer. The gadget's content is
  cut at the edges of the area between them. Only a dialog of the gadget
  stands over the whole launcher, and the host draws its frame.
- A failure in the footer starts with the title of the result whose action
  ran, or else with the gadget's name (ADR 216).
- There is no primitive for an input field. A gadget that needs a password
  or a token declares a secret setting, which the host draws and stores.

There is no label that says which gadget a view belongs to, and no mark for
gadgets that did not come with Torchsnap.

## Consequences

- A gadget is Rust code and a manifest. It has no `frontend/` folder, and
  there is no SDK for TypeScript. A `[frontend]` table in an older manifest
  does not stop the gadget from loading. The host ignores it and does not
  check the paths in it.
- The primitives are part of the gadget API, so a change to one is a change
  of that API (ADR 63).
- Whoever adds a primitive also has to draw it in
  `crates/torchsnap-ui/src/primitive/`. The app does not compile until then.
- A gadget can't offer a text field in its own UI. What the user types
  reaches it through the launcher's search field or a setting.
