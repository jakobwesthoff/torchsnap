# 113. Look up a bare command binary on the fixed PATH at each spawn

Date: 2026-11-19

## Status

Accepted

Amends [40. WASM plugin command API](0040-wasm-plugin-command-api.md) (a bare binary name is looked up at each spawn)

Amends [66. Bind command grants to what the install review shows](0066-bind-command-grants-to-what-the-install-review-shows.md) (what the fixed `PATH` lets a same-user writer do)

## Context

A command rule names its binary as a bare name or an absolute path
(ADR 40). A call is matched against the rule by the exact string, and
the host spawns that string with `tokio::process::Command::new` in
`crates/torchsnap-core/src/caps/command.rs`. For a bare name the
operating system searches the child's `PATH`, which ADR 66 fixes to
`/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin`. A
gadget cannot set `PATH`, and the host's own `PATH` is not passed on.

The search runs at every spawn. On a Mac with Homebrew, the Homebrew
prefix is writable by the user who installed it (on Apple silicon
`/opt/homebrew/bin`). A process running as that user can place a
program there under a granted name that the system directories do not
provide, such as `rg` or `jq`, and every later spawn of a gadget with
that grant runs it.

Resolving the name to an absolute path once, when the gadget loads,
would fix the path for the gadget's lifetime. It would not stop a
program placed there before the gadget loads, and a process that can
write into the Homebrew prefix already runs code as the user.

## Decision

A bare binary name stays a lookup on the fixed `PATH` at each spawn.
The host does not resolve it at load, and it does not limit the lookup
to directories the user cannot write.

This is a known limit of the command API: a grant of a bare name
trusts whatever program carries that name in the fixed `PATH` at the
moment of the call. A gadget author who needs one specific program
names it by its absolute path.

## Consequences

- Homebrew tools work from both Homebrew prefixes without absolute
  paths in the manifest, so one manifest covers Intel and Apple silicon
  Macs.
- The install review shows the name the rule grants, not the program a
  later call will run.
- A same-user process that writes into a directory of the fixed `PATH`
  can change what a granted bare name runs. The command API does not
  defend against it.
