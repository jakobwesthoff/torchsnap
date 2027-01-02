# 8. Step back through the view stack with Escape in the mode the user picks

Date: 2026-03-25

## Status

Accepted

## Context

A view takes the place of the result list in the launcher (ADR 6). The user
can get there in several ways. They type the prefix of the view, run an
action of a result, run an action of another view or press a global
shortcut. In the calculator's history, for example, an action opens a second
view with the details of one entry.

Escape is the key that leads out again, and it also empties the search
field. With a view open and text in the field, one press could therefore
empty the field, go back a level or close the launcher.

## Decision

**The launcher remembers where a view was opened from.** A view that an
action of the result list opened goes back to that list, with its query and
its selected row. A view that another view opened goes back to that view.
The launcher opens the earlier view anew and gives it the text and the
selected entry it had.

This way back is a stack of at most 4 levels. When it is full, the newest
level is replaced.

Two kinds of views stand alone, without a way back:

- A view with a prefix opens as if the user had typed the prefix and the
  query, also when an action asked for it.
- A view that a global shortcut opened closes the launcher on Escape when
  the field is empty.

**The user picks what Escape does**, in Settings under General, "Escape
key":

- **Clear**, the default, empties the whole field, a prefix included. When
  the field is empty, Escape goes back a level, or closes the launcher when
  there is no way back.
- **Step back** first removes the text after the prefix and then the prefix.
  With an empty field it does the same as Clear.
- **Close** closes the launcher at once, from a view too.

Three things come first in every mode, one for each press. Escape closes an
open dialog. It takes the focus back to the field when another control has
it (ADR 125). And while the field shows a preview of the selected entry,
such as an old calculation, it brings the user's own query back.

**One function decides all of this**, `escape_outcome` in the launcher's
`escape.rs`. The hint for Escape in the footer comes from the same function,
so it always says what the key will do.

**A view never receives Escape.** Only a dialog that the view shows answers
to it. Escape presses the cancel button, or the only button of a dialog that
just informs. A dialog for which the gadget names no message for Escape
stays open. The hint in the footer still says "Cancel" then, though the key
does nothing.

A view can ask to be closed with the effect `close-view`. The launcher then
does what Escape does in Step back after the query is empty, whatever mode
the user picked. Going back a level always works. The launcher closes, or
the prefix goes, only when the user has done nothing since the action that
led to the request (ADR 110).

## Consequences

- The earlier view is built from the gadget's state again. What it kept only
  for itself, apart from the text and the selection, is gone.
- When a session ends by itself, for example because the gadget crashed, all
  levels go, as they belong to the same gadget. The launcher then shows the
  result list. If a shortcut had opened the first view, the field is empty
  and the launcher stays open.
