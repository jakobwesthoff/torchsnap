# 169. Let gadgets act on the system only within 30 seconds of a user action

Date: 2026-12-22

## Status

Accepted

Amended by [217. Let programs press keys and run entries over the control channel](0217-let-programs-press-keys-and-run-entries-over-the-control-channel.md): a `run` or a `key` over the control channel counts as a user action too.

## Context

Gadgets can do things that the user notices at once, such as opening a web
page or putting a text on the clipboard. The manifest of a gadget, the file
that lists its permissions, says which of these it may do. It does not say
when.

A permission alone is therefore not enough. A gadget that may open web
pages and runs a timer every 50 ms could open 20 browser tabs a second, or
replace the clipboard as often, with nobody pressing a key.

The host, the part of Torchsnap that runs the gadgets, can tell the two
cases apart. When it calls a gadget because the user did something, the
call carries a stamp with the time of that key press or click (ADR 110).

## Decision

A gadget can act on the system only within 30 seconds of a user action. The
rule covers these calls:

- opening a URL or a path, and showing a path in the file manager (ADR 42);
- writing to the clipboard (ADR 166);
- the app's own commands, such as quitting Torchsnap (ADR 176);
- starting an action of the computer, such as a restart (ADR 177);
- opening an application or a settings pane (ADR 182).

The host reads the time from the stamp of the running call. The 30 seconds
count from the key press or the click, also when the gadget first has to
wait for something. A gadget can, for example, fetch a text from a server
after a key press and copy it when the answer arrives.

Without a recent stamp the call fails with `denied` and the text `needs a
user action`. The gadget's console gets a warning.

A click on a button of the gadget's settings page is a user action like
any other, so its call has a stamp too. A link that the user clicks in a
view of a gadget does not go through the rule, as the click itself opens
it.

The rule covers no other calls. Two cases lie close to the list above: a
gadget may set dark mode at any time, so that it can switch by the time of
day (ADR 179), and one that watches the clipboard hears of copies at any
time (ADR 191).

## Consequences

- A call without a stamp can do none of the above. This holds for a timer,
  a changed setting, the start of the gadget and a search in the launcher,
  and also for what follows a sleep or the file dialog.
- A gadget can't clear a secret from the clipboard after a wait. The rule
  makes no exception for an empty text.
- When a result takes longer than 30 seconds, the gadget can't open or copy
  it by itself. The user has to act again.
- One user action allows any number of calls for 30 seconds.
- A gadget can get around the rule with a program it may run (ADR 44), such
  as `pbcopy`, which writes the clipboard on macOS, or `torchsnap
  --trigger`, which counts as a press of a gadget's shortcut. The user sees
  the programs when they install the gadget.
- The gadget SDK has a fake of the host for a gadget's own tests. It does
  not check the rule, so a test does not notice a call that comes too late.
