# 95. Decode untrusted pictures on a pool of their own that gives up a hung decoder

Date: 2026-11-17

## Status

Accepted

## Context

Torchsnap draws pictures it did not make: the icons and pictures of gadgets
and the favicons of websites. To draw such a file, it first decodes it,
which means it turns the file into pixels.

A file can be built so that its decoding takes very long or never ends. The
thread that decodes it can't be interrupted from outside. So each such file
can take a thread away until Torchsnap is restarted.

Calls into gadgets and other work that has to wait run on a shared pool of
threads (ADR 94). If pictures were decoded there too, one that never ends
would hold a thread that gadget calls need.

## Decision

Every picture that a gadget or a website supplied is decoded on a pool of
its own, the image pool. It runs three jobs at once. The transformations of
pictures that gadgets start run there too, with a time limit of their own
(ADR 204). The code is in
`crates/torchsnap-gadget-services/src/images/image_pool.rs`.

**Each source of pictures has a share.** A gadget may run two jobs at once
and a website one, so a single source can't hold all three threads. The jobs
that a source may have waiting, and those of the whole pool, are limited
too. The pool refuses what goes beyond that.

**A job that has run for 15 seconds counts as hung.** After that time the
launcher and Settings no longer wait for its picture. The time in the queue
does not count. Its thread can't be freed, so the pool starts another one in
its place and goes on with the next job. It does so for up to six hung jobs,
which limits how many threads hostile files can take.

**A hung job keeps its place in its source's share.** A gadget with one hung
job decodes its other pictures one at a time. With two it gets no pictures
until one of the jobs ends or the gadget is started again. A note on the
gadget's card in Settings tells the user so. A website with a hung job waits
until that job ends.

**Whoever waits for a picture gives up as well.** The launcher and Settings
wait 15 seconds, and the lookup of a website's favicon 10. This time
includes the wait for a thread, so a picture that misses it is not always to
blame:

- When the picture had been decoding for at least 2 seconds, Torchsnap takes
  it for one that hangs the decoder. The launcher does not decode it again
  until it is opened the next time, Settings and the favicon lookup not
  until Torchsnap is restarted.
- When it was still waiting, had only just started or was refused, Torchsnap
  asks again later.

Icons of applications don't go through this pool. Torchsnap writes those
files itself, into its icon cache, and decodes them on the shared pool.
ADR 175 describes how the two are told apart.

## Consequences

- A decode that never ends keeps its thread until Torchsnap is restarted.
  When nine jobs hang, six of them replaced and three not, the pool stands
  still until one of them ends.
- A gadget whose two jobs hang shows a placeholder for its good pictures
  too.
- Two gadgets with slow pictures can make everyone else's wait for up to 15
  seconds.
- A gadget that looks up a website waits for the favicon to be decoded, for
  at most 10 seconds.
- New code that decodes a picture from outside submits it to this pool and
  names its source.
