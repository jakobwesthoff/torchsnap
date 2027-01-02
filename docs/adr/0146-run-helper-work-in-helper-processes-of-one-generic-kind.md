# 146. Run helper work in helper processes of one generic kind

Date: 2026-12-09

## Status

Accepted

## Context

Some of Torchsnap's work is heavy and short, such as compiling a gadget
(ADR 147). When it runs inside Torchsnap, the memory it takes can stay with
Torchsnap long after the work is done. A crash in it ends the launcher, and
work that hangs can't be stopped.

A process of its own solves all three, as the system cleans up when the
process ends. But then Torchsnap has to start that process, talk to it and
notice when something goes wrong with it. Compiling is only the first work
of this kind, so this part should not be written for it alone.

## Decision

**Such work runs in a helper process, and all kinds of helpers share one
mechanism.** A helper is a small program that lies next to Torchsnap's own.
Torchsnap starts it, sends it requests and reads its answers. The shared
part is the module `torchsnap_base::helper`. A new kind of helper adds only
its name, its messages and the work itself.

These rules hold for every helper:

- **It gets nothing from Torchsnap but the requests.** It starts with an
  empty environment and with `/` as its working directory. The two talk over
  the helper's standard input and output.
- **It has to match the app.** The helper first reports the version of its
  messages and an identity, a value that both sides must share. When one of
  them differs, or no report comes within 10 seconds, the helper counts as
  not started.
- **Large data is passed on in pieces.** A request and an answer can carry
  raw bytes beside the message. Torchsnap passes them on as they come and
  never holds them as a whole, so its own memory stays small.
- **Every request has a time limit.** Torchsnap ends a helper that takes
  longer. It does the same when a helper sends something it can't read. The
  limit does not stop the sending of the request itself. A helper reads its
  input all the time, so only a bug in it could block that.
- **A failure of the helper is only a failed request.** Torchsnap learns how
  the process ended and keeps the last lines the helper wrote to its error
  output. What the failure means, and what the user reads about it, is up to
  the code that sent the request.

A helper also ends when Torchsnap does, because its standard input closes
then.

## Consequences

- Every kind of helper is one more program to build, sign and ship.
  `packaging/helpers.toml` lists them, and the build and the checks of a
  release read that list.
- On macOS each helper is signed on its own and gets no entitlements, the
  exceptions from macOS's protection that the app itself has (ADR 33). Work
  that needs one can't move into a helper as it is.
- The app and its helpers have to be built in one call of cargo. Otherwise
  cargo may build a library they share with different features, and the
  identities no longer match. `just start` and the bundle recipes do this.
