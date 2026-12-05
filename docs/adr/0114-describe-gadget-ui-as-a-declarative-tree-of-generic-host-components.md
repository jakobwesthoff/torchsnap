# 114. Describe gadget UI as a declarative tree of generic host components

Date: 2026-11-20

## Status

Accepted

Supersedes [13. Allow plugins to provide custom UI components for the result area](0013-allow-plugins-to-provide-custom-ui-components-for-the-result-area.md)

Amends [78. Custom gadget views are out of scope until their UI is designed](0078-custom-gadget-views-are-out-of-scope-until-their-ui-is-designed.md) (the design ADR 78 waits for is this one; ADR 78's other decisions stand)

## Context

The GPUI build has no web view, so the React views of ADR 13 do not run
(ADR 78). Gadgets show result rows only. The calculator has no result
view, `2+2` typed without a prefix shows nothing, the emoji picker has no
grid and the clipboard history does not open.

Third-party gadgets with their own UI are a goal, and a gadget's code is
untrusted (ADR 36). A gadget that paints pixels or receives keys could
imitate the launcher, for example with a fake password prompt.

## Decision

**A gadget describes its UI as a tree of generic host components.** The
host draws the tree with `torchsnap-ui` components and owns every key,
focus, Escape, selection, scroll, size, colour, the footer and the
accessibility tree. A gadget never sees a key, a pixel size or a colour.
A node kind exists when it carries host behaviour (selection, lazy
content, actions) or host-drawn content a composition cannot give. No
kind names a use case: there is no `emoji-grid`, only a grid whose cells
get content.

**Launcher only.** Gadget UI appears in the launcher window and nowhere
else. Panels and forms are a later option outside the current steps.
Settings stay data that the host draws from the manifest (ADR 77) and
show no gadget views.

**The inline view.** A search result is always a row. A gadget may return
one inline view beside its rows: a block of display nodes with its own
frame, drawn above the result list and not part of it, with actions
through the six action slots. It is the first keyboard stop. Each inline
carries a score from 0 to 1 000 and the highest wins; a tie goes to a
bundled gadget, then by gadget id. Only a gadget holding the
`inline-view` permission, shown in the install review, may send one. The
same block may stand above a view's list.

**Sessions and the view stack.** A launcher view is a session in the Elm
shape: `open`, `update`, `view`, `subscriptions`, `close`, with the
view's own message type. One guest call per batch of events returns the
new tree, effects and subscriptions. `search` stays one stateless call
per keystroke. A view's name and prefix, and a gadget's search prefixes,
are constants in its code that the host reads once after `enable`; the
manifest has no title, placeholder or prefix for a view. A view may open
another view of its gadget. Escape on an empty query goes back to the
previous one, the stack is at most 4 levels deep, and dismissing the
launcher clears it.

**Two update levels.** The gadget value has `Gadget::update` for
gadget-wide state. Each open view has a model with its own `update`.

**Trust.** Every tree passes one validator, in the model crate, in the
host and in the author's tests. Beyond that:

- The search field, the frame around the content and the footer are
  drawn by the host alone. Gadget content lays out inside a clipped well
  between them. A gadget cannot position absolutely, open a popover or
  modal, or raise a notice.
- There is no gadget chip and no marker for gadgets outside the bundle.
- Tones only: a gadget has no own colours, fonts or pixel sizes, and
  content has no key caps.
- Gadget UI has no input fields, so there are no secret fields. A secret
  is a `secret` setting that the host draws and stores.
- A gadget's footer message carries the gadget's name.
- An action activates only against the tree version the user saw. An
  activation within 400 ms of a change to the node's action or text is
  dropped (the dwell rule). An action the gadget flags destructive gets a
  host-drawn confirmation first.
- Five effects that change what the user works with (`set-query`,
  `select`, `open-view`, `dismiss`, `open-settings`) are honoured only
  while the user's latest interaction is current (the user-stamp rule).
- Session ids and request ids carry no authority: the host looks each up
  by the calling gadget.

**The host refuses what it cannot draw.** A view whose tree is invalid or
needs a newer vocabulary than the host knows is refused and never shown
in part or replaced by rows. At run time the session shows the host's
error state with the gadget's name and the reason. An inline view the
host refuses is not shown, and the footer line names the gadget.

**Guest bounds come before any gadget draws UI.** The host bounds
hostcall fuel, memory and guest time before the first gadget-drawn view.
Guest time is bounded by an epoch deadline, which works under the Winch
compiler at wasmtime 49.0.5 at no measurable cost. A call that runs out
takes the crash path of ADR 112.

The steps that carry this out are tracked from
`01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md`.
The guest bounds are
`01M7V7QX7243H0YRG54TK7RH9Z-bound-guest-fuel-memory-time-and-file-reads-before-gadgets-draw-ui.md`,
the inline view
`01M7V7W0VK9W001NX91FQWVQM6-show-a-gadget-drawn-inline-view-above-the-results-and-give-the.md`
and the launcher views
`01M7V7QKZ85R1RE17W56QA63AQ-add-launcher-views-with-lists-driven-by-gadget-sessions.md`.

## Consequences

ADR 13's React components, `sendMessage` bus and the plugin-owned
keybindings are not the model for gadget UI. A gadget cannot take the
keyboard, so the host's Escape function decides every Escape press.

The gadget's UI is checked before it is drawn: a tree that breaks a
structural rule is refused, and a data problem such as an over-long list
is repaired and logged to the gadget's console.

Gadgets that return `CustomUI` or `InlineUI` today keep showing rows
until the steps above land.
