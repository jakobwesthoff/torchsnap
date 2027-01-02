# 125. Give Tab, the arrows and Escape fixed jobs in a view

Date: 2026-11-23

## Status

Accepted

## Context

The launcher is made for the keyboard. The user types in the search field,
the arrows move through the results, and Return runs the selected one. The
focus stays in the search field all the time.

A gadget can show a view in place of the results (ADR 6). A view can have
more than a list, such as buttons, links in a text, or a long text that
scrolls beside the list. The user has to reach all of that without the
mouse. The gadget can't take care of it, because it never sees a key press
(ADR 83).

## Decision

**The host gives the keys the same jobs in every view, and a gadget can't
change them.**

**Tab moves between the parts of a view, the arrows move inside one.** Tab
and Shift+Tab go from the search field through the stops of the view, in the
order of its tree, and back. A stop is a part that takes the focus:

- a list or a grid as a whole,
- a tab group, which is a group of entries such as a row of buttons,
- a single button,
- a scrolling area,
- a link in a text.

In a list, a grid or a tab group, the arrows move the selection, and Return
and the footer belong to the selected entry. In a tab group, the host works
out from the places of the entries which one is next in a direction. In a
scrolling area, the arrows scroll by a line, and PageUp and PageDown by its
height. On a link, the footer says where it leads, such as "Opens
example.com".

**While the search field has the focus, one list or group still gets its
keys.** So the user can type and choose without pressing Tab. It is the
first list, grid or tab group to choose from, unless the gadget marks
another one. It takes only the keys it can use, and the field keeps the
rest. A list with one column, for example, leaves Left and Right to the text
cursor.

**Ctrl+D and Ctrl+U scroll from the search field.** They move one scrolling
area of the view by half its height, such as the detail beside a list. The
gadget marks which one. Without a mark it is the view's first list of lines
to read, such as code, in which there is nothing to choose. The footer shows
the keys only while there is something to scroll.

**Escape first leads back to the search field.** When the focus is in the
view, Escape does nothing else, and the footer says "Back to search". From
there it does what the user has picked in Settings (ADR 8).

**A dialog keeps the focus.** While a dialog of the view or a confirmation
is open, Tab reaches only what is in it. Escape closes the dialog, and the
focus goes back to the search field.

## Consequences

- A gadget decides the order of Tab only through the order of its tree.
- An entry inside a list is no stop of its own. Tab passes over the whole
  list.
- The footer of the launcher tells the user what a key does at the moment.
  Whoever changes the job of a key has to change its hint there too.
- A view can also stand on the gadget's page in Settings, where there is no
  search field. ADR 30 says how the keys work there.
