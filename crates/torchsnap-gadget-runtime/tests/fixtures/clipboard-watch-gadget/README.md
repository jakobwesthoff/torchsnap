# Clipboard watch test gadget

A test gadget that subscribes to the clipboard and reports what it gets. For
each `clipboard-changed` event it reports the problem `call`, then one more
for each copy it takes. A test reads them from the effects of the gadget's
calls.

Before it reports, it reads dark mode. The test's host can block that read, so
a test can keep the call running while more copies arrive.

A settings action changes what it does:

- `deaf` takes the subscription out of its list, and `listen` puts it back.
- `skip` leaves the copies of the next copy event.
- `trap` makes the next copy event trap.
- `hold` reads dark mode, so a test can hold a call that has no copy.
