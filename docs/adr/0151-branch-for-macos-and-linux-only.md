# 151. Branch for macOS and Linux only

Date: 2026-12-10

## Status

Accepted

## Context

Some code has to differ from one operating system to the next. Rust decides
at compile time which version goes into a build, by conditions such as
`cfg(target_os = "macos")`.

Torchsnap is released for macOS and Linux. Windows may follow. The question
is what the code says about the systems that we don't support yet.

## Decision

The app, the crate `torchsnap-app`, has code for exactly two systems, macOS
and Linux. It has no placeholder for others, as nobody compiles it for them.

The crates below the app that don't use GPUI, the UI framework, also compile
for Windows. Examples are the crate with the system services and the one
that runs the gadgets. A system without an implementation of a service gets
the one that refuses every call, `Platform::unsupported()`. What exists only
on Unix stands behind `cfg(unix)`. CI checks this on Linux and Windows, and
`just check-portable` does the same on one machine.

We don't write code for Windows ahead of time. Where a crate would not
compile without a call of Windows, it has one, such as for reading a part of
a file.

## Consequences

- When Windows is supported, the app gets a branch of its own for it.
- Code for Linux is marked as such and not as "everything but macOS".
- A dependency that exists only on macOS or Unix, in a crate that is checked
  for Windows, needs a condition. Without one CI fails.
