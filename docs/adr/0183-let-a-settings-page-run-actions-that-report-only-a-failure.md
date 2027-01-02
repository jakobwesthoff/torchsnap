# 183. Let a settings page run actions that report only a failure

Date: 2026-12-29

## Status

Accepted

## Context

A gadget describes its page in Torchsnap's Settings as a list of items, and
Torchsnap draws them (ADR 28). Most items hold a setting. But some things a
user wants to do there are no setting, such as clearing the history of the
calculator or looking for newly installed applications.

For these the page needs a button that runs code of the gadget. The user
also has to learn how it ended, and the page has to cope with a gadget that
takes long or never answers.

## Decision

**An item of type `action` shows a button, and a click runs the action in
the gadget.** The gadget gets the event `settings-action` with the `id` of
the item, and does the work when it handles the event. The manifest can give
the item a question, such as "Delete all calculation history?". The page
then asks it before the action runs.

**The page shows a failure and nothing else.** When an action fails, a
sentence that says what did not work and why (ADR 216) stands in red under
the item until the action runs again. The gadget gives this sentence with
the effect `fail`. An effect is what a gadget asks Torchsnap to do in its
answer to a call. An error of the call itself shows in the same place.

An action that worked leaves no message, as it shows in what it changed. A
page can also show figures, such as the number of stored calculations. It
loads them again after each action, so a cleared history shows at once.

**The page waits at most 10 seconds.** After that it says that the gadget
did not answer in time. An action that has already started goes on in the
gadget. One that still waits for a free thread is cancelled.

An action ends in the host like everything else the user starts in a gadget
(ADR 214). That is where its effects are judged and its failure is written
to the log. Leaving the page does not stop it, as the user asked for it.

## Consequences

- A gadget that wants to report more than a failure shows it itself, with a
  view on its page (ADR 30). The application launcher does this to say what
  a rescan found.
- An action that can take longer than 10 seconds has to return at once and
  do its work in a task (ADR 108). A failure of the task does not show under
  the item, so the gadget shows it in a view or reports it as a problem on
  its card in Settings.
