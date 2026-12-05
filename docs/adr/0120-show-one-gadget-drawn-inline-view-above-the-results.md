# 120. Show one gadget-drawn inline view above the results

Date: 2026-11-21

## Status

Accepted

Amended by [130. Give the gadget API 0.11 its shape and the manifest ids and permissions](0130-give-the-gadget-api-0-11-its-shape-and-the-manifest-ids-and-permissions.md)

Amended by [125. Draw large collections, grids, details and images in launcher views](0125-draw-large-collections-grids-details-and-images-in-launcher-views.md)

Amends [78. Custom gadget views are out of scope until their UI is
designed](0078-custom-gadget-views-are-out-of-scope-until-their-ui-is-designed.md)
(the launcher draws one view of a gadget, the inline view above the
results)

Builds on [114. Describe gadget UI as a declarative tree of generic host
components](0114-describe-gadget-ui-as-a-declarative-tree-of-generic-host-components.md).

Amended by [140. Build gadget UI from layout primitives shared by host and SDK](0140-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)

## Context

ADR 114 lets a gadget return one inline view beside its rows: a block of
display nodes in its own frame above the result list, chosen by score
among all gadgets, behind the `inline-view` permission. This ADR records
how the gadget API, the host and the launcher carry that out, and the
limits a tree of gadget UI is held to.

## Decision

**A search answer is a record of two trees.** `query-response` holds an
optional rows tree (`results`), an optional inline tree (`inline`), the flag
`wake-gadget` and properties; the old list of `scored-entry` records is gone, and both WIT
packages are at 0.6.0. A gadget that sends no rows tree takes no part in
the list: a fresh search shows none of its rows, and a refresh leaves the
rows it sent before. An empty rows tree removes its rows. `inline: none`
takes the gadget's inline view back for the query, on a refresh as well.

**The host validates every tree on the wire table**, with one set of
limits for every gadget (`Caps::HOST`):

| Limit | Value |
|---|---|
| Nodes in a tree | 2 000 |
| Depth (a fallback counts as a level) | 24 |
| Children of a layout container | 256 |
| Key after cleaning / before cleaning | 1 to 128 bytes / 512 bytes |
| Kind name | 64 bytes |
| Properties of a node | 64 |
| Elements of one list property | 4 096 |
| Elements of all list properties of a tree | 16 384 |
| Text of a tree | 2 MiB |
| One-line text | 256 graphemes |
| Block text | 128 000 characters |
| Rows of a results tree | 512 |
| Facts of a facts node | 64 |
| Command of an action | 4 KiB |

A broken structural rule refuses the tree; a broken data rule is
repaired and named in a diagnostic. The SDK's test harness runs the same
validator on every answer, so a gadget's test fails where the host would
refuse.

**An inline view holds display nodes only**: stacks, dividers, spacers,
texts, icons, badges, facts, progress bars and times. An action inside
the content, a collection, a detail view or a form refuses the view;
markdown, code and images refuse it as kinds of a later step. A refused
inline view never costs the gadget's rows. The launcher's footer names
the gadget and the rule for four seconds or until the next key, at most
once every two seconds per gadget.

**Paths name every node apart.** A node's path joins its ancestors' keys
and positions; a keyed segment escapes `%`, `/` and `#`, and an unkeyed
one is `#` and its position, so no key spells another node's path.

**One inline view wins.** The highest score wins, from 0 to 1 000 with
higher scores counting as 1 000. A tie goes to a bundled gadget, then to
the lower gadget id. A bundled gadget is one loaded from the app bundle,
or from the development root when `gadgets/bundled.toml` lists it. Each
winner the launcher is told about carries a serial, and the host sends
the winners in the order it picked them. An action runs only for the
owner, key and serial of the view the host holds; a withdrawn or replaced
view runs nothing.

**The launcher draws the view as the first stop of the selection.** The
frame is 56 to 140 points high, as its content needs; text wraps and
what does not fit is clipped at the bottom. The rows of a page give room
to the frame's measured height, and to 140 points until the frame has
been laid out once, so the card never grows beyond the window. On a new
query the view takes the selection until the user moves it: Down goes to
the first row, Up from the first row back to the view, and the view's
slot keys run its actions while it is selected. A key pressed within
400 ms after a refresh changed the selected view, or after a late view
took the selection from a row, is dropped with "Changed, press again",
shown as a warning.

**A display name must read as itself.** A name with control, direction
or invisible characters, a blank name and a name over 40 graphemes are
refused. So is a name whose confusable skeleton, taken before and after
case folding with spaces and combining marks dropped, equals that of
"Torchsnap", a native gadget, a bundled gadget or, at install, an
installed gadget.

**A link names an `http` or `https` host and nothing else.** A link with
a user-info part, a host that is not ASCII (an internationalised name
only as punycode), a malformed or over-long host, a host whose last label
is a number unless it is a dotted quad of four decimal parts of 0 to 255
without leading zeros (`16843009`, `0x7f.1`, `127.1` and `0177.0.0.1` are
refused), a label that starts with `xn--` and is empty after it or ends
in a hyphen (`xn--apple-.com`), a port above 65 535,
whitespace, a control character, a backslash or more than 2 048 bytes is
refused. The model crate holds the rule; the release notes'
links use the same rule.

## Consequences

The calculator answers math typed without a prefix with its value over
the expression as an inline view. The control channel's snapshot reports
the inline view by its gadget, key and title. A gadget built for API 0.5
does not load until it is rebuilt.
