# 129. Keep the user's switch when a gadget crashes

Date: 2026-12-31

## Status

Accepted

Amends [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md)

Amends [100. Keep the gadget with the app's commands always on](0100-keep-the-gadget-with-the-app-s-commands-always-on.md)

Amends [115. Start a crashed gadget again and turn it off at its fourth crash within an hour](0115-start-a-crashed-gadget-again-and-turn-it-off-at-its-fourth-crash-within-an-hour.md)

## Context

The setting `enabled.<id>` holds the switch of a gadget, the user's choice of
whether it runs. A gadget crashes when a call into it traps or runs past one
of its limits. At the fourth crash within an hour, the host turns the gadget
off (ADR 115), and it does so by writing and saving `enabled.<id> = false`
(ADR 12).

The gadget then stays off after every later start of Torchsnap, although the
user never turned it off. A fault that only one run of the app has keeps the
gadget away until the user notices and turns it on again. The always-on
gadgets have no switch, so their crash box needed a button of its own that
writes the setting (ADR 100).

## Decision

A crash leaves `enabled.<id>` as the user set it. The fourth crash within an
hour turns the gadget off until the user clicks **Retry** or Torchsnap starts
again. The three restarts of ADR 115 stay.

Settings show the switch as on, and a box under it that reads "`<name>`
crashed. Details in the log file." The launcher notice reads "`<name>`
crashed". Both texts are the same for every gadget.

The box has a **Retry** button, as the box of a failed start has. It starts
the gadget without writing the setting, and the count of crashes starts at
zero. Turning the gadget off removes the message.

The views on the gadget's page in Settings close with the fourth crash. The
page opens new ones once the gadget starts again.

A gadget that an earlier version of Torchsnap turned off stays off. Its
stored setting does not tell whether the user or a crash wrote it.

## Consequences

- The crash hook, the callback that tells the host of a crash, writes no
  setting. The user writes `enabled.<id>`, and so does the launch, for a
  gadget with no stored switch and for the always-on gadgets.
- The stored write was also what took a crashed gadget's inline view off the
  screen, so the hook now hands that to the gadget's queue of changes.
- A gadget that crashes every time it runs is started up to four times after
  each start of Torchsnap.

Three rare cases are left as they are:

- A settings thread that falls more than 256 announcements behind applies
  every stored setting again. A crashed gadget whose switch is on then starts
  once more, with a count of zero.
- The crash hook marks the gadget as off a few lines before it records the
  crash. A user who turns the gadget off and on in between sees the message
  on a running gadget, until the user turns it off or Torchsnap starts again.
- The shortcut rows of a crashed gadget can be edited, although none of its
  shortcuts is registered.
