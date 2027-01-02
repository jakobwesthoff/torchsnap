# 145. Tell the user what did not work and why in one sentence

Date: 2027-01-02

## Status

Accepted

Amends [6. Dispatch entry actions through gadget commands in fixed slots](0006-dispatch-entry-actions-through-gadget-commands-in-fixed-slots.md)

Amends [15. Settings pages are data, gadget settings are declared in the manifest and a gadget's view can stand on its page](0015-settings-pages-are-data-gadget-settings-are-declared-in-the-manifest-and-a-gadget-s-view-can-stand-on-its-page.md)

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md)

## Context

When an action, a view or a settings page fails, Torchsnap shows the user a
line of text. Part of that line comes from the gadget and part from the host,
the code of the app that runs the gadgets. The launcher put the title of the
entry and the word "failed" in front of whatever text arrived, so a user could
read "Safari failed: open URL: not found". Other lines named a function of the
code, and the launcher and the settings page worded the same failure in two
ways.

## Decision

**The user reads one sentence that says what did not work and why:**
`Could not <do what>: <reason>`, such as "Could not change the network: no
ZeroTier token is configured". It has no full stop and names nothing that
exists only in the code. Where "Could not" reads wrong, a plain sentence takes
its place, such as "The gadget is turned off".

- **Whoever knows what was tried writes the sentence.** For an action that is
  the gadget, in the text of `fail`, the effect that reports a failure. The
  host writes it for what it does itself, such as opening a view, and takes the
  gadget's error as the reason.
- **The launcher puts a name in front**, as `<name>: <sentence>`. The name is
  the title of the entry the user ran, or else the name of the gadget. A
  settings page shows the sentence alone, as the gadget's name already stands
  on the page.

## Consequences

- The same failure reads the same in the launcher and on a settings page.
- The log repeats the sentence behind its own start, "Could not run the entry
  <id>:".
- The host does not check how a gadget words its text. A gadget that passes on
  a bare error shows a bare error.
- A reason can still hold the words of the operating system or of a library.
