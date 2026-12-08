---
title: "Find out why a gadget's permission list was open after scrolling the Gadgets page"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite]
---
# Find out why a gadget's permission list was open after scrolling the Gadgets page

Seen on the Mac on 2026-12-08 (bundle of main at `aa53204aa`, fresh
throw-away profile, macOS set to show scroll bars always). After the
Settings window's Gadgets page was scrolled to its end with the mouse
wheel, the permission list of "Open URL" (Network · Opens links ·
Clipboard) showed open. Every other card was closed. Nobody clicked it:
the only clicks were "Gadgets" and, after the picture, "Developer" in
the sidebar. The pointer rested over the card list, at about (564, 371)
pt from the window's top left corner, which after the scroll lies on the
row of the Open URL disclosure. Jakob asked for this todo in asqr round
242 ("Todo zum Nachstellen").

Picture: logbook of the Linux rewrite work,
`design/mac-checks-2026-12-08/shots/03-settings-gadgets-end.png`.

## What is known

- Outside tests the list starts closed: `starts_open` in
  `crates/torchsnap-app/src/windows/settings/pages/gadgets.rs` returns
  `false` without `cfg(test)`, and `permission_line` passes it to
  `Disclosure::default_open`.
- So something toggled the `Disclosure`
  (`torchsnap-ui/src/controls/disclosure.rs`) after the first draw:
  a scroll or momentum event read as a click, a hover, or a click the
  report missed. Not reproduced yet.

## To find out

Reproduce on the Mac: scroll the Gadgets page with the pointer over a
disclosure row, with and without the bars always shown, and watch
whether the disclosure toggles. If a scroll toggles it, write a test that
scrolls over a `Disclosure` and expects it closed, then fix it. If it
does not reproduce, close this todo with that result.
