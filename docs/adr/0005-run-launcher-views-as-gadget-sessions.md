# 5. Run launcher views as gadget sessions

Date: 2026-03-25

## Status

Accepted

Amends [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [47. Take search prefixes from gadget code and remove the 0.7 gadget interfaces](0047-take-search-prefixes-from-gadget-code-and-remove-the-0-7-gadget-interfaces.md)

Amended by [15. Settings pages are data, gadget settings are declared in the manifest and a gadget's view can stand on its page](0015-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest-and-a-gadget-s-view-can-stand-on-its-page.md): a view can also stand on a gadget's settings page.

Amended by [34. Bind every key from key tables with a column per system and draw shown keys from them](0034-bind-every-key-from-key-tables-with-a-column-per-system-and-draw-shown-keys-from-them.md): keys come from tables with a column for macOS and one for Linux, and a held Return no longer confirms a dialog.

Amended by [48. Draw large collections, grids, details and images in launcher views](0048-draw-large-collections-grids-details-and-images-in-launcher-views.md): a view can send lists of any length as excerpts, and draw grids, images, markdown and a detail pane.

Amended by [123. Run every gadget as a WASM component](0123-run-every-gadget-as-a-wasm-component.md): no gadget is native any more, so every view comes from a WASM gadget.

## Context

ADR 35 describes gadget UI as a tree of primitives and shows one such
tree, an inline view, above the results. A gadget such
as the calculator needs more: a view of its own in the result list's
place, with a list the user moves through and runs actions on, that
follows what is typed.

A view runs the gadget's code on every keystroke and every action, while
the launcher has to stay responsive and must never run an action the user
did not see. The gadget's calls already run one at a time on its lane
(ADR 44).

## Decision

- **Two tiers.** The default display is the ranked result list, which the
  host draws and ranks. A gadget takes the place of the result list with a
  view. A view opens in one of two ways: the query starts with the view's
  prefix, or an action of a result row or of another view asks for it with
  the effect `open-view`. The Escape function below decides how a view
  ends.
- **Views in the Elm shape.** A view is a type that implements the SDK's
  `View`: `open` builds its model from the gadget value and the request,
  `update` takes one event (the query, the resting selection, a setting, a
  message), `view` returns the tree, `subscriptions` names timers, the
  selection and settings, and `close` ends it. A gadget lists its views in
  `define_gadget!(MyGadget, views: [...])`. The gadget WIT has the `ui`
  export (`describe`, `open`, `update`, `close`) and the `ui-host` import
  (`notify`).
- **Names and prefixes come from code.** The host reads each view's name,
  title, prefix and frecency flag through `ui.describe` when the gadget is
  enabled. The title is optional and is what people call the
  view: the gadget's Settings page names the view by it, and by its name
  without one. A view's prefix routes the query to the view; prefix
  conflicts between gadgets are settled as for search prefixes, and the
  bundled prefix table (ADR 47) lists the search and the view prefixes
  of each bundled gadget.
- **Sessions on the gadget's lane.** Every open view is a session. Its
  events wait in the lane in order; a newer query, selection, timer tick
  of one key or change of one setting replaces a waiting one of its kind,
  and an action or a message is a barrier nothing moves across. A gadget
  holds at most 8 sessions. A `notify` waits 50 ms after a UI call, and a
  session holds at most 64 that its view has not taken.
- **Versioned action tables.** Core keeps the actions of the tree the
  launcher painted last and of the newer ones, at most 8 versions. An
  activation names the version, the stop's path and the slot; one the
  host no longer holds is dropped quietly. The launcher's port takes a
  `UserActivation`, which only the launcher's key and click handlers
  build, and clippy's `disallowed-methods` holds that: each call site
  names its reason in an `#[expect]`.
- **Effects by entry point and stamp.** Core judges a view call's effects
  by what the call was: the user's open and a call with a user event may
  ask for every UI effect, opening Settings only when the call answered
  typing or an action; a rebuild and an open without the user's stamp may
  only show a message; a call without a user event may only show a
  message or close. `rerun-query`, `report-problem` and
  `clear-problem` pass from every call. The launcher then honours a
  stamped effect only while its stamp is the latest interaction, and
  judges `close-view` by what Escape would do: going back a level always,
  closing the launcher or the typed prefix only with the latest stamp.
- **The dwell is the app's, for what the gadget does on its own.** Core
  marks an update gadget-initiated when its call took an event no user
  input caused: a timer tick, a setting change, a message, or a query
  without the user's stamp, such as the echo of the gadget's own
  `set-query`. A call that took such an event beside the user's is
  gadget-initiated too. An open, a rebuild's included, never is. An
  activation within 400 ms of a gadget-initiated update, with no input of
  the user's since, is dropped with "Changed, press again" when that
  update changed what the selected stop reads or runs, or moved the
  selection. The change counts for the stop's key and holds through later
  trees that leave the stop as it is. An update that answers the user's
  input holds nothing back. In the result list, only a refresh holds Enter
  back: rows a refresh changed under the selection, and an inline view a
  refresh changed or that took the selection.
- **The view stack.** A view an action of the result list opened goes back
  to that list with its query and its selected row; a view another view
  opened goes back to that view, which opens again as a rebuild, without a
  stamp, with the text and the selected stop it had. The stack keeps at
  most 4 levels, and a full one replaces its top. A view whose gadget holds
  its prefix opens as if the prefix and the query were typed; a view a
  global shortcut opened closes the launcher on Escape on an empty field.
- **One Escape function.** One function decides what Escape does, in
  order: close a host overlay, take focus from another control of the
  card back to the field (nothing else happens on that press, ADR 48), then the table of the Escape mode the user picks
  in Settings, General, "Escape key" (`launcher.escape`):
  - Clear, the default: a field with text, a prefix included, is emptied;
    on an empty field a view an action or another view opened goes back a
    level, and anything else closes the launcher.
  - Step back: the text after the prefix is cleared, then the prefix is
    removed, then the empty field acts as in Clear.
  - Close: the launcher closes, from a view too.

  The footer's Escape hint comes from the same function. A view never
  receives Escape. A view's `close` effect is decided by the Step back
  table on an empty query, whatever the mode.
- **Who filters a view's list.** The gadget does. A view ranks its lists
  by the query of `Event::Query` with `ui::Matcher` of the gadget UI
  crate, which runs `nucleo-matcher` in the configuration of the host's
  catalog search, so a gadget's scores sort as the catalog's do. The
  host's matcher ranks only the catalog. Each ranked list then goes to
  the host as an excerpt (ADR 48).
- **Paging.** The result list pages by rows. A view's stops page through
  the list's geometry (ADR 48).
- **A dataless file is refused in a view's call.** A view's own call that
  reads a file in iCloud that is not downloaded gets an error at once
  instead of holding the launcher; the gadget reads it in a task.
- **Frecency per view item.** A run action of a view's item counts as a use
  under `view:<view>:<key>` when the view records frecency, except the
  Settings slot.
- **Destructive actions ask first, when the user turned that on.**
  Settings, General, "Confirm destructive actions"
  (`launcher.confirm_destructive`) is off by default, and then a
  destructive action runs as any other. On, an action marked destructive
  on a view's stop or on a result row opens a modal dialog over the whole
  card: `<label>: <title>?`, or `<title>?` when the title starts with the
  label as a whole word. Result rows carry the flag from a native
  gadget's actions and from a WASM gadget's search response; a search's
  inline view drops it, and the validator reports that. Restart, Shut
  Down, Log Out and Empty Trash are marked destructive.
  - Focus moves to the action's button. Tab and the arrows move between
    it and Cancel, Return or Space presses the focused button, and Escape
    or Cancel ends the question with focus back in the field and the text
    as it was. A Return or Space the platform repeats while the key is
    held presses nothing. A click elsewhere on the card does nothing; a
    click outside the card closes the launcher, which ends the question
    unanswered.
  - The dwell is checked when the key asks, not again when the user
    confirms. Confirming runs the action of the tree painted then.
  - A newer tree that changes the stop, a search message after which no
    row reads and runs as the one asked about, a new query, a view that
    opens or closes and the hide end the question unanswered.
- **What reaches assistive technology.** Focus stays in the query field
  until a confirmation moves it into its dialog, which is a modal dialog
  named by its question; the card behind it is hidden from assistive
  technology while it is open. The selected stop is the field's active
  option with its place among the stops, and each session has one polite
  announcer for the view's static text and status, said on change and at
  most once in 2 s. The host's own lines are never held back.
- **No per-action shortcut.** A view's actions run by the slot keys only.
  A shortcut property added later is limited to the shortcut allowlist:
  Cmd, Ctrl or Alt held, not a host key, at most 16 per surface.

## Consequences

- An inline view that answers a search late and takes the selection from
  a row runs on Enter at once.
- A session that ends without the launcher closing it, at a bottom level
  a global shortcut opened, leaves the plain launcher with an empty field
  instead of closing it.
- The calculator's history moved behind `=` into a view with an entry view
  on top, and its search answers only without a prefix. A view's list
  holds at most 512 items (`limits::MAX_LIST_ITEMS`), so the calculator lists
  its newest 512 calculations.
- A native gadget can have views; the clipboard's history is one.
- Large collections, the grid and the detail pane are decided in ADR 0048.
  A view runs tasks that belong to its session, as ADR 0044 describes.
