# 30. Let a gadget's view stand on its settings page

Date: 2026-04-08

## Status

Accepted

## Context

A gadget describes its settings page in its manifest, as a list of items
such as switches and sliders, and the host draws them (ADR 28). The host is
Torchsnap as seen from a gadget. These items are fixed controls. The one
that shows content of the gadget, the `stats` item, is for display only. So
with these items alone, a gadget cannot put buttons of its own into what it
shows. The dictionary, for example, shows on its page why an import failed,
together with a button to try again.

In the launcher a gadget can do this already, with a view: it describes its
content as a tree of simple elements, the host draws the tree, and each
action of the user goes back to the gadget.

## Decision

**An item of type `view` shows one of the gadget's views on its settings
page.** It can stand at any place among the other items, and a view shows
once on a page.

The page opens a session for each such item. A session is one running
instance of a view (ADR 6). It lasts while the page is shown and the gadget
is enabled. The view learns from the `surface` field of its open request
that it stands in Settings, where no search text exists.

The page draws the view with the same code as the launcher
(`components/gadget_view/` in the app). Tab moves through the parts of the
view that take the focus, among the page's own controls. The arrow keys move
the selection inside such a part, and Enter or Space runs the action of what
is selected. The action reaches the view as a message, as in the launcher.

A settings page is not a launcher, so a view can do less there:

- **No lists, grids, scrolling areas or overlays.** The page grows with its
  content and scrolls as a whole, so there is no fixed height to hold the
  first three. An overlay, a dialog over the whole launcher card, has no
  card here to cover. The host refuses a tree that contains any of them.
- **No effects on the launcher.** An effect is something a gadget asks the
  host to do, such as closing the launcher. From a settings page a view can
  report a failure, which shows under the item. It can also use the effects
  that concern the gadget as a whole, such as reporting a problem for the
  gadget's card in Settings. The host drops all others (ADR 208).
- **No pictures**, neither images nor icons that are pictures. Only the
  launcher window loads and decodes those of a view. Here a placeholder
  shows instead.

## Consequences

- The manifest cannot know which views the code defines. A wrong name
  shows only when the page opens the view. The SDK's test harness finds it
  earlier, when a test starts the gadget.
- A gadget has at most 8 sessions at a time, and each `view` item takes one
  of them beside the view in the launcher.
- A view has no input fields, as the tree has no element for them. A value
  the user enters stays a fixed item of the page.
- The view is not told what is selected in it.
- Two safeguards of the launcher are missing. The page does not hold back a
  key press when the gadget has just changed the action under it (ADR 7),
  and it does not ask before an action marked as destructive (ADR 9).
