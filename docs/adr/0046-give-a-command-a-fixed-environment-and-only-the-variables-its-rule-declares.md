# 46. Give a command a fixed environment and only the variables its rule declares

Date: 2026-04-27

## Status

Accepted

## Context

A gadget can start a program when a rule in its manifest grants the program
and its arguments (ADR 44). Every program also gets a set of environment
variables, short texts with a name. Some of them change what the program
does. `PATH` says where it finds other programs, `HOME` where the user's
configuration lies, and `LD_PRELOAD` or `NODE_OPTIONS` can make it load
further code.

A program normally inherits these variables from the one that starts it.
Here that would be Torchsnap, and the variables may hold secrets, such as
`PGPASSWORD`. Filtering out the known ones does not help, as such a list
always misses some. If the gadget could set any variable, it could make the
program load code that its rule doesn't show.

## Decision

A command starts with an environment that the host, the part of Torchsnap
that runs the gadgets, puts together. Nothing else gets in, except the
variables that the rule declares.

**What every command gets:**

- A few settings of Torchsnap's own environment, such as the language and
  the time zone. On Linux, the variables that lead to the desktop session
  are among them, such as `WAYLAND_DISPLAY`. Without them, a program could
  not show a notification.
- A `PATH` that the host fixes for each system. On macOS it has the folders
  of Homebrew for Intel and for Apple silicon Macs, so one rule fits both.
  Gadgets mostly run programs installed with Homebrew, and these look up
  further programs there themselves.
- A `HOME` and a `TMPDIR` that point to two empty folders, made for this
  call and removed after it. So the program doesn't find the user's
  configuration there.

**What a gadget can add.** A rule declares each variable that a call may
set, with a constraint for its value like the ones for arguments:

```toml
[permissions.command.env]
GIT_AUTHOR_NAME = { kind = "regex", pattern = "[A-Za-z ]{1,64}" }
```

The host refuses a call that sets another variable, or a value that does not
fit. The user sees the declared variables in the install review.

A rule can't declare `PATH`, `HOME`, `TMPDIR` or the variables of the
desktop session, nor those that are known to make a program load code. The
list of these is only a second safeguard and can't be complete. The first is
that the user sees every variable a rule declares.

**Paths in a value.** When the gadget chooses a path at the call, the rule
has to declare the variable as a path below a folder. The program gets the
path with all links resolved. A value that only has to match a pattern must
not contain a `/`, so that it can't name a place elsewhere. A fixed value
may contain a path only if it is absolute.

The values that differ between macOS and Linux are in one type,
`CommandProfile` in `crates/torchsnap-gadget-services/`. The code that
starts a program is the same on both.

## Consequences

- Programs that look for their configuration in `HOME`, such as git, don't
  find the user's. Programs that ask the system for the home folder, such as
  ssh, still do.
- On macOS, a program can also ask the system for the user's temporary
  folder and cache folder, and then it gets the real ones.
- A web address that changes from call to call can't be passed in a
  variable, as it contains a `/`. Only a fixed one can.
