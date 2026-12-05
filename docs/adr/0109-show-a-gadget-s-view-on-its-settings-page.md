# 109. Show a gadget's view on its settings page

Date: 2026-11-30

## Status

Accepted

Amends [77. Settings pages are data; gadget settings are declared in the manifest](0077-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest.md) (a tenth item type, `view`)

Amends [101. Run launcher views as gadget sessions](0101-run-launcher-views-as-gadget-sessions.md) (a session can belong to a settings page)

## Context

A settings page is data that the host draws (ADR 77). The `stats` item shows
a tree of primitives, for display only, and the page's other items are fixed
controls. A gadget cannot put its own buttons on its page. Launcher views run
as sessions on the gadget's lane with an owner, tab stops, commands and
pictures (ADR 101).

## Decision

- **A tenth item type, `view`.** `type = "view"` with `view`, the name of one
  of the gadget's views, and an optional `label`. It stands at any place on
  the page, stores no value and has no `enabled-when`. A view shows once on a
  page. The name follows the id rule of views, and the manifest cannot know
  the gadget's views, so the page checks the name when it opens the view and
  the SDK's test harness checks it when a test starts the gadget.
- **A session per item.** The page opens a view session for each `view`
  item while it is shown and the gadget is enabled, and ends it when the page
  is left or the gadget is turned off. A gadget holds one launcher session and
  one settings session per `view` item, at most 8 sessions in all.
- **A typed surface.** The WIT `open-request` has a field `surface`
  (`launcher` or `settings`), which the SDK gives a view as
  `OpenRequest::surface`. A view on a page has no query.
- **Actions are the view's messages.** The commands of a tree's actionables
  reach the view as `Event::Msg`. The settings actions of ADR 77 stay for the
  fixed `action` items.
- **One renderer and one owner.** The settings page draws the tree with the
  renderer, owner, keyboard state and `ViewSelectionMove` of the launcher, which live in
  `views/` of the app and reach their window through the `ViewHandler`
  trait. A view's tab stops are tab stops of the page: Tab moves through them
  among the page's own controls, the arrows move the selection of the
  focused tab group, and Return or Space runs the primary action.
- **A tree check of its own.** The host reads the tree as `Root::SettingsView`:
  the rules of a launcher view's tree, and in addition no `virtual_list`,
  `virtual_grid`, scrolling `div` or `overlay`, each refused with its reason.
  Inputs (`input`, `slider`, the select component) are not primitives yet,
  so a tree cannot hold one.
- **Effects of a settings view.** The host judges every call of a settings
  session as one that may only show a message: `show-message` shows under the
  item, `rerun-query`, `report-problem` and `clear-problem` pass for the
  gadget, and every other effect is dropped and named in the console.
- **No gadget API version bump.** The change is made in place in 0.12, which
  is not released.

## Consequences

- A settings view loads no pictures: its `image` nodes and picture icons stay
  unloaded, since the decoding goes through the launcher's port.
- A settings view is not told where its selection rests, and the page
  applies no dwell and asks for no confirmation of an action the view marks
  destructive.
