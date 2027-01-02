# 6. Run launcher views as gadget sessions

Date: 2026-03-25

## Status

Accepted

## Context

What the user types in the launcher usually leads to a list of results from
many gadgets. Some gadgets need more than rows in that list. The calculator,
for example, shows the history of its calculations. The user searches it,
moves through it and runs actions on its entries. For this a gadget can show
a view, which takes the place of the result list.

A gadget describes its view as a tree of simple elements, and the host, the
part of Torchsnap that runs the gadgets, draws it (ADR 83). So the gadget's
code runs again whenever something changes: for each letter typed, each
action and each timer of the gadget. That code can be slow, and the launcher
has to stay responsive meanwhile. It must also never run an action that the
user did not see.

## Decision

**An open view is a session.** A session lasts from the opening of the view
until it closes, and the gadget keeps the state of the view for that time. A
view opens when the user types its prefix, such as `=` for the calculator
(ADR 121), or when an action or a global shortcut asks for it. Without a view
the launcher shows the result list, which the host draws and ranks.

**A view turns events into a new tree.** The SDK's trait `View` has the
shape known from the Elm language. `open` builds the state. `update` takes
one event, such as a new query or an action the user ran, and changes the
state. `view` then returns the tree for that state. A view never sees a key
or a position on the screen, as the host owns the search field, the
selection and the scrolling.

**The gadget and each open view have a state of their own.** The state of
the whole gadget changes in `Gadget::update`. A view can read it, and sends
the gadget a message when something in it has to change.

**The events of a session wait in the gadget's lane.** The lane is the queue
that runs a gadget's calls one at a time (ADR 107), so the launcher sends an
event and does not wait for the answer. While events wait, a newer query
replaces an older one. The same holds for the selection, for a timer and for
a setting. An action or a message of the gadget to its view is never
replaced, and no event is merged across it, since what it does can depend on
what came before.

**An action runs only from a tree the host still knows.** Each tree has a
version, and the host keeps the actions of the tree on screen and of the
newer ones, at most 8 versions. When the user runs an action, the launcher
names the version, the place in the tree and the slot, which is the kind of
action such as copy or delete (ADR 10). If the host no longer has that
version, nothing runs.

Only a key press or a click can run an action. The launcher has to hand over
a `UserActivation`, a value that stands for the user's input. Clippy refuses
every place that builds one unless the code there gives a reason, so a timer
or a message cannot get one unnoticed.

**The gadget filters the lists of its view.** The host ranks only the
entries that gadgets publish for the result list (ADR 120). A view gets the
query and ranks its own items with `ui::Matcher`. The host uses the same
matcher, so the scores of both sort alike.

**A view has no shortcuts of its own.** Its actions run by the keys of their
slots. If such shortcuts are added later, each has to hold Cmd, Ctrl or Alt
and must not be a key of the host, and a view gets at most 16.

## Consequences

- A gadget can have at most 8 sessions at a time. Views on its settings page
  (ADR 30) and views that are still closing count too.
- A session has an id, and so has a request that a gadget started. Knowing
  an id gives no access. The host looks it up among those of the calling
  gadget, so the id of another gadget counts as unknown.
- A gadget can send messages to its open views with `notify`. They wait
  until 50 ms after the gadget's last view call, so that a view that
  notifies itself does not run in a loop. A session holds at most 64
  messages that its view has not taken yet.
- A view opens again from `open` when the user comes back to it from another
  view (ADR 8), so `open` has to be cheap.
- A view's call does not wait for a file that is in iCloud and not on the
  Mac. The read fails at once. The view has to let a task of the gadget read
  the file, and not one of its own (ADR 108).
- The keyboard focus stays in the search field while the user moves through
  a view. For assistive technology, the field names the selected entry and
  its place in the list.
