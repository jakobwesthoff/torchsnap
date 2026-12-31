# 35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results

Date: 2026-11-27

## Status

Accepted

Amends [8. Route a search to the catalog and to every gadget, and stream the answers](0008-route-a-search-to-the-catalog-and-to-every-gadget-and-stream-the-answers.md)

Amends [15. Settings pages are data, gadget settings are declared in the manifest and a gadget's view can stand on its page](0015-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest-and-a-gadget-s-view-can-stand-on-its-page.md)

Amends [19. Bound a gadget by its component imports and manifest permissions, guard its paths and defer signing](0019-bound-a-gadget-by-its-component-imports-and-manifest-permissions-guard-its-paths-and-defer-signing.md)

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amends [48. Draw large collections, grids, details and images in launcher views](0048-draw-large-collections-grids-details-and-images-in-launcher-views.md)

Amends [50. Send the gadget UI tree as strict JSON between an author crate and a host crate](0050-send-the-gadget-ui-tree-as-strict-json-between-an-author-crate-and-a-host-crate.md)

Amended by [5. Run launcher views as gadget sessions](0005-run-launcher-views-as-gadget-sessions.md): a view runs as a session with `open`, `update`, `view`, `subscriptions` and `close`, and Escape follows the mode the user picks.

Amended by [49. Let the layout engine size everything drawn inside the window](0049-let-the-layout-engine-size-everything-drawn-inside-the-window.md): the host computes no size that the layout engine can produce, and a view gets the whole area when its root asks for it.

Amended by [105. Give catalogs and query answers row limits of their own](0105-give-catalogs-and-query-answers-row-limits-of-their-own.md): a search answer may hold 1,024 rows, not 512, and has caps of its own.

Amended by [111. Ignore a field of a row the host does not know](0111-ignore-a-field-of-a-row-the-host-does-not-know.md): the host ignores an unknown field of a row, while primitives and actions still refuse one.

Amended by [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md): no gadget is native any more, so a display name is compared only with "Torchsnap" and the bundled and installed gadgets.

## Context

Gadget views used to be React components in a gadget's `frontend/`
folder, built with Vite against a TypeScript SDK. The GPUI build (ADR 33) has
no web view, so none of this runs there. Gadget settings are pages the
host draws from the manifest (ADR 15).

Third-party gadgets with their own UI are a goal, and a gadget's code is
untrusted (ADR 19). A gadget that paints pixels or receives keys could
imitate the launcher, for example with a fake password prompt.

A tree made of fixed high-level kinds forces the host to keep rules of its
own for how they combine, and a gadget cannot build a layout those kinds
do not offer. The primitives follow one principle: each does what one
expects without special rules, as flexbox does when no sizes are set, and
every rule that changes that behaviour can be set by the author. Authors
and the SDK's components build any layout from them. The host's special
rules become settings a component chooses.

## Decision

[The gadget UI specification](../spec/gadget-ui.md) holds the details.

**A gadget describes its UI as a tree of primitives that the host
draws.** The primitives are `div`, `text`, `time`, `icon`, `image`,
`markdown`, `virtual_list`, `virtual_grid`, `actionable`, `tabgroup`,
`overlay` and `animate`. The host draws the tree with `torchsnap-ui` and owns every key,
focus, Escape, selection, scroll, the footer and the accessibility tree. A
gadget never sees a key. One renderer draws every tree, a gadget's and
the host's own, from the root down, with one `render` function per
primitive. The props of the primitives are the wire types.

**Components are shared.** Everything above the primitives, such as the
list entry, `card`, facts, badge, group, empty state, status line, list
with detail, button, code, progress and placeholders, is a component
written once in the GPUI-free crate `torchsnap-ui-kit` (`gadgets/ui-kit`):
a function that returns a tree of primitives. The host's own UI and the
gadgets call the same components, so both look the same through the same
code.

**Layout is CSS flexbox without host rules.** taffy's defaults apply
through GPUI, with no rules of the host's own. A gadget names sizes in
points, as fractions of the parent or as auto, gap and padding included.
A `div` lays out as flex or
as a grid of equal columns, and sets overflow per axis. A view is as high
as its content, at most the area.

**The look is tokens.** Text size is one of nine steps with `base` at
14 px, plus weight, family and colour. A `div` takes fill, border per side
and radius. One colour token serves text, icons, fills and borders (ADR
52). A deviation per state (hover, selected, focused, pressed,
disabled) is set by the gadget for every state, focus included. A gadget
has no raw colours or fonts, and content has no key caps.

**Keyboard through tab stops.** An `actionable` makes its subtree one
entry with a key, actions and an accessibility label. One walk over the
tree collects the tab stops: an actionable joins the stop of the
`tabgroup` it is in, or gets a stop of its own. Inside a stop the arrows
move the selection, by the members' bounds in a tabgroup and by index in a
virtual list or grid. While the search field has focus, the keys the
active group takes go to the group, and the field keeps the rest. A modal
`overlay` holds focus until Escape; the host draws its own confirmation of
destructive actions with the same component.

**Collections and roots.** A `virtual_list` names `row_height` and
`section_height` in points; a row is any tree, cut to that height, and a
`placeholder` tree stands for rows not sent yet. A `virtual_grid` names a
minimum cell width and an aspect ratio and also takes a `placeholder`. Result and catalog rows stay data records
drawn with the shared list entry. The stats item of a gadget's settings
page shows a tree of primitives, for display only. A view has no inline
block.

**Launcher and settings.** Gadget UI appears in the launcher window and
in the stats item of a gadget's settings page. Settings pages stay data
that the host draws from the manifest (ADR 15).

**No frontend folder.** Gadgets have no `frontend/` folder, and the
repository has no TypeScript SDK. The manifest parser accepts `[frontend]`
and its subtables and ignores them, so a manifest written for views still
loads. The host reads no file a `frontend.*` field names, so it does not
check those paths either. The WIT package and the Rust SDK keep one
version. A gadget is Rust code and a manifest; building one needs no bun.

**A search answer is a record of two trees.** `query-response` holds an
optional rows tree (`results`), an optional inline tree (`inline`) and the
flag `wake-gadget`. A gadget that sends no rows tree takes
no part in the list: a fresh search shows none of its rows, and a refresh
leaves the rows it sent before. An empty rows tree removes its rows.
`inline: none` takes the gadget's inline view back for the query, on a
refresh as well. A search result is always a row.

**The inline view.** A gadget may return one inline view beside its rows:
a tree of primitives with a score, in its own frame above the result list
and not part of it. It is a root of the search answer, not a node of a
view. Only a gadget holding the `inline-view` permission, shown in the
install review, may send one.

- Each inline carries a score from 0 to 1 000 and the highest wins; a
  score above 1 000 refuses the view (`MAX_INLINE_SCORE`). A tie goes to a bundled gadget, then to
  the lower gadget id. A bundled gadget is one loaded from the app bundle,
  or from the development root when `gadgets/bundled.toml` lists it.
- Each winner the launcher is told about carries a serial, and the host
  sends the winners in the order it picked them. An action runs only for
  the owner, key and serial of the view the host holds; a withdrawn or
  replaced view runs nothing.
- The launcher draws the view as the first entry of the results' selection; the focus stays in the search field. The frame is 56 to
  140 points high (`MIN_CARD_HEIGHT`, `MAX_CARD_HEIGHT`), as its
  content needs; what does not fit is clipped at the bottom. The rows of a
  page give room to the frame's measured height, and to 140 points until
  the frame has been laid out once, so the card never grows beyond the
  window.
- On a new query the view takes the selection until the user moves it:
  Down goes to the first row, Up from the first row back to the view, and
  the view's action keys run its actions while it is selected. A key
  pressed within 400 ms after a refresh changed the selected view, or
  after a late view took the selection from a row, is dropped with
  "Changed, press again", shown as a warning.
- A refused inline view is not shown and never costs the gadget's rows.
  The launcher's footer names the gadget and the rule for four seconds or
  until the next key, at most once every two seconds per gadget.

**Limits.** The host validates every tree with one set of limits for every
gadget (`Caps::HOST`):

| Limit | Value |
|---|---|
| JSON text of a tree | 16 MiB |
| Nodes in a tree | 2 000 |
| Depth | 24 node levels |
| Children of a layout container | 256 |
| Key after cleaning / before cleaning | 1 to 128 bytes / 512 bytes |
| Elements of one list property | 4 096 |
| Elements of all list properties of a tree | 16 384 |
| Text of a tree | 512 KiB |
| One-line text | 256 graphemes |
| Block text | 128 000 characters |
| Rows of a results tree | 512 |
| Command of an action | 4 KiB |

Every broken rule refuses the tree, with the node's path and the reason;
the host repairs nothing, so the author fixes the tree where it is made.
Every text field is a `Line` or a `Block`, which hold only text that fits:
`new` refuses one that does not, and `sanitized` makes text that comes from
data, such as a copied clip, fit by cleaning it and cutting it to the length
of a line or a block. The SDK's test harness runs the same
checks on every answer, so a gadget's test fails where the host would
refuse.

**Wire format.** Every props type implements a trait `PrimitiveProps`
(serde, its wire name, its key and a check of what its type cannot
express). A node is an object with the primitive's name as its only
key. Every wire type refuses unknown fields.

**Paths name every node apart.** A node's path joins its ancestors' keys
and positions; a keyed segment escapes `%`, `/` and `#`, and an unkeyed
one is `#` and its position, so no key spells another node's path.

**A display name must read as itself.** A name with control, direction or
invisible characters, a blank name and a name over 40 graphemes are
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
in a hyphen (`xn--apple-.com`), a port above 65 535, whitespace, a
control character, a backslash or more than 2 048 bytes is refused. The
model crate holds the rule; the release notes' links use the same rule.

**Sessions and the view stack.** A launcher view is a session in the Elm
shape: `open`, `update`, `view`, `subscriptions`, `close`, with the
view's own message type (ADR 5). One guest call per batch of events
returns the new tree, effects and subscriptions. `search` stays one
stateless call per keystroke. A view's name and prefix, and a gadget's
search prefixes, are constants in its code that the host reads once after
`enable`; the manifest has no title, placeholder or prefix for a view. A
view may open another view of its gadget. Escape follows the Escape mode
the user picks in Settings (ADR 5), so on an empty query it goes back to
the previous view, closes the launcher or does nothing more, as the mode
says. The stack is at most 4 levels deep, and dismissing the launcher
clears it.

**Two update levels.** The gadget value has `Gadget::update` for
gadget-wide state. Each open view has a model with its own `update`.

**Trust.** Every tree passes one validator, in the host crate and in the
author's tests. Beyond that:

- The search field, the frame around the content and the footer are drawn
  by the host alone. Gadget content lays out inside a clipped well between
  them. A gadget cannot position absolutely outside it, open a popover, or
  raise a notice. A modal `overlay` is drawn by the host.
- There is no gadget chip and no marker for gadgets outside the bundle.
- Gadget UI has no input fields, so there are no secret fields. A secret
  is a `secret` setting that the host draws and stores.
- A gadget's footer message carries the gadget's name.
- An action activates only against the tree version the user saw. An
  activation within 400 ms of a gadget-initiated change to the node's
  action or text is dropped (the dwell rule). An update that answers the
  user's input holds nothing back (ADR 5).
- An action the gadget flags destructive gets a host-drawn confirmation
  first, when the user turned `launcher.confirm_destructive` on (ADR 5).
- Five effects that change what the user works with (`set-query`,
  `select`, `open-view`, `dismiss`, `open-settings`) are honoured only
  while the user's latest interaction is current (the user-stamp rule).
- Session ids and request ids carry no authority: the host looks each up
  by the calling gadget.

**The host refuses what it cannot draw.** A view whose tree is invalid or
needs a newer vocabulary than the host knows is refused and never shown
in part or replaced by rows. At run time the session shows the host's
error state with the gadget's name and the reason.

**Guest bounds come before any gadget draws UI.** The host bounds
hostcall fuel, memory and guest time before the first gadget-drawn view.
Guest time is bounded by an epoch deadline. A call that runs out
takes the crash path of ADR 12. The guest bounds are in ADR 45, and the
launcher views in [5. Run launcher views as gadget sessions](0005-run-launcher-views-as-gadget-sessions.md).

## Consequences

React components, a `sendMessage` bus and plugin-owned keybindings are not
the model for gadget UI. A gadget cannot take the
keyboard, so the host's Escape function decides every Escape press.

The gadget's UI is checked before it is drawn: a tree that breaks any rule
is refused, and the refusal with its path is logged to the gadget's
console.

The calculator answers math typed without a prefix with its value over the
expression as an inline view. The control channel's snapshot reports the
inline view by its gadget, key and title.
