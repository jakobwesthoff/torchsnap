---
title: "Work out how a gadget view could put its own content into the launcher's footer bar"
kind: investigation
component: gadget-host
status: needs-discussion
origin: discussion
tags: [api-design, ux, gpui-rewrite]
---
# Work out how a gadget view could put its own content into the launcher's footer bar

A gadget view draws only the area between the search field and the footer bar. The footer bar (`crates/torchsnap-app/src/windows/launcher/parts/launcher_footer.rs` with the hint bar of `crates/torchsnap-ui/src/layout/hint_bar.rs`) belongs to the host and shows the selection's actions and their keys. A gadget can set a plain one-line message there with the `show-message` effect (WIT `effect`), which the host rate-limits per session (`limit_lines` in `crates/torchsnap-gadget-runtime/src/runtime/lane_sessions.rs`). It cannot put content of its own there that follows the selection and carries marks, icons or its own layout.

## The first use

The emoji picker (`gadgets/app-torchsnap-emoji-picker/src/lib.rs`, `caption`) draws a 28 pt line under its grid that names the selected emoji (`:seal:  seal`, the query's letters marked). The grid above it is rarely a whole number of rows high, so its last row is cut off right above that line. Jakob noticed this on 2026-12-02. Asqr round 162 showed ten ways to deal with it, among them `footer-caption`: the name moves to the left of the footer bar, the hints move to the right, and the grid gets the whole height. In the mock the name was in the base text size, larger than the hints, and drawn by the host with no marks.

Jakob, 2026-12-02 (round 162): "das wäre grundsätzlich vielleicht am sinnvollsten, aber das fass will ich jetzt eigentlich nicht auf machen aber vielleicht könntest du wirklich mal nen todo erstellen, in dem wir beleuchten wie ein gadget den inhalt der statuszeile vielleicht rendern könnte und diese sache hier als beispiel nennst, wo man das als erstes einsetzen könnte. aber rein optisch gefällt mir das noch nicht, das sizing und die art gefallen mir noch nicht und die highlight farbe fehlt, aber das wäre ja dann sowieso noch offen"

## To find out

- What a gadget would send: a text line with highlights only, or a small tree of primitives (text, icon, badge). Where it goes in the view tree, the SDK and the WIT contract, and how it changes with the selection without a round trip per key (the picker's caption follows the selection today through `Sub::selection()`).
- How the footer shares its room: gadget content on the left and the hints on the right, what happens when both are long, and what the footer shows while no gadget view is open.
- How it looks. The mock of round 162 did not convince Jakob: the size and the style were off, and the query's marks were missing. Size, colour and marks need a design pass with pictures.
- Accessibility: what a screen reader announces when the content changes.
- How it relates to `show-message`: whether a status content replaces that line, sits beside it, or the message becomes one case of it.
- Which other gadgets would use it (counts, a status, the selected item's details), so the contract does not fit the picker alone.

## Result expected

Options for the contract and the layout, with a recommendation and pictures, so Jakob can decide whether and how to build it.

## Relations

- Relates to: [Show a view's newest footer line instead of letting one through per two seconds and counting the rest](01M8MKXBPVHZPAJQDE9P8HMFF5-show-a-views-newest-footer-line-instead-of-letting-one-through-per-two.md)
- Relates to: [Give gadget views actions of their own in the footer](01M85WCRF6QN5KDEGX6H0GDN4V-give-gadget-views-actions-of-their-own-in-the-footer.md)
