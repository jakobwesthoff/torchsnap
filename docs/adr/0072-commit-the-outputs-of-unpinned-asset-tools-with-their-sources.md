# 72. Commit the outputs of unpinned asset tools with their sources

Date: 2026-10-02

## Status

Accepted

## Context

Many of Torchsnap's files are made by a tool from another file, such as the
compiled app icon or the background picture of the DMG window. Such an
output can be made anew in every build, or it can be committed beside its
source.

The repository pins some tools to an exact version, for example all Rust
crates through `Cargo.lock`. They give the same output on every machine.
Others come from elsewhere: parts of macOS, Xcode, tools installed with
Homebrew. What they write can change with the machine that runs them.

An image model, which draws a picture from a description, goes further. The
same picture is not guaranteed a second time, and a script needs an API key
and spends money to call it.

## Decision

The output of a tool that the repository does not pin is committed together
with its source. The output of a pinned tool is made in the build and not
committed.

This is a guideline and no strict rule. Each case is decided by what is
practical there.

The app icon follows it: its sources and the compiled files are both tracked
(ADR 71). So does the crate picture in `docs/development/`, which Graphviz
lays out.

**The repository has no script that calls an image model.** No script reads
a key for one or spends money. A picture from a model is committed as the
model returned it, and a README beside it says how it was made: the model,
the date, the prompts and the pictures that went in.

The DMG background in `assets/dmg-background/` is such a picture.
`tools/build-dmg-background` makes the final TIFF file from it with programs
that come with macOS. The TIFF is committed too, and every DMG is built with
it (ADR 55).

## Consequences

- A build needs none of the unpinned tools for these files. It uses the same
  file on every machine, whatever version of macOS it has.
- Whoever changes a source has to run its tool and commit both. The build
  does not notice an output that is older than its source.
- A new DMG background is made by hand, with the steps in the README. The
  old picture may not come out again, so the committed file is the only
  original.
