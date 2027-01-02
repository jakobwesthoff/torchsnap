# 136. Run the screenshot tests with the other tests and compare the Linux pictures in CI

Date: 2026-12-03

## Status

Accepted

## Context

A screenshot test draws a component or a window of Torchsnap into an image
and compares it with a picture stored in the repository, its reference. So
it notices when a change alters how something looks. This only helps if the
tests run with every check. When they had to be started separately, a change
of the theme altered 19 pictures of windows and no check noticed.

The same window does not come out the same on every computer. macOS and
Linux draw text differently, so each has references of its own. But two
computers with the same system can differ as well. We compared 434 pictures
on the computers that GitHub provides for CI:

- **Linux:** every picture differed a little from its reference, by at most
  3 of 255 steps in a colour. The computer has no graphics card and draws
  with lavapipe, a program that does the work of one. Drawn with lavapipe on
  a developer's computer, the pictures were the same in every pixel.
- **macOS:** 408 pictures differed, nearly all at the edges of letters and
  by up to 110 steps. GitHub had an older macOS than the Mac that drew the
  references.

## Decision

The screenshot tests are ordinary tests. `just test` runs them with all
others, and no Cargo feature turns them on. `just test-visual` runs only
them.

**On Linux they always draw with lavapipe**, also on a computer with a
graphics card. The references in `tests/references/linux/` are drawn that
way, so the comparison can ask for the same colour in every pixel. The
script `tools/nextest` and `just test-unit` select lavapipe.

**CI compares the pictures on Linux.** This is the general check that
nothing moved or changed its look. If it fails, CI offers the pictures that
don't match for download.

**The macOS pictures are compared on a developer's Mac.** The macOS job in
CI leaves the screenshot tests out, as its computer can't draw the
references. It does so with a profile, a set of options for the test program
nextest (ADR 130), called `without-screenshots`.

**At most two screenshot tests run at once.** On Linux they draw on the
processor, which the other tests use fully at the same time.
`.config/nextest.toml` sets this limit and the profile.

## Consequences

- A change that alters a picture turns CI red until its Linux references are
  updated. `just test-visual-update` stores the new ones.
- CI does not notice an outdated macOS reference. Whoever changes how
  something looks updates these on a Mac.
- lavapipe has to be installed on Linux, also with a graphics card.
- A test started on Linux in another way, such as with plain `cargo test` or
  `just test-target`, draws with the graphics card and can differ by a few
  steps.
