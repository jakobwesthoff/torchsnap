# 90. Hand the gadget host its directories as a value and its services once

Date: 2026-12-27

## Status

Accepted

Amends [21. Run commands only as the manifest rules grant, bind them to what the install review shows and resolve the program at each call](0021-run-commands-only-as-the-manifest-rules-grant-bind-them-to-what-the-install-review-shows-and-resolve-the-program-at-each-call.md)

Amended by [136. Split the host's services into the system and the shell](0136-split-the-host-s-services-into-the-system-and-the-shell.md): `HostServices` is split into `SystemServices` and `ShellServices`, and `GadgetHost::new` takes both.

## Context

`HostServices` answered seven directories through methods that could not
fail in the app, which built them from one `AppDirs` value. The gadget host
held the services in its provisioning context and also took them as a
parameter of `execute`, `execute_inline`, `trigger_shortcut` and
`start_shortcut_reactor`.

## Decision

The provisioning context holds `AppDirs` and the `PlatformPaths` built
from it, which the app also gives the install review. The directory methods
of `HostServices` and `HostError::Directory` are removed. `GadgetHost::new`
takes the services, and no other public method of the host takes them.

The command capability takes the own directories from `AppDirs::own_dirs`
of the provisioning context when a gadget loads, where ADR 21 names
`HostServices::own_dirs`.

## Consequences

- An implementation of `HostServices` holds only calls into the system.
- Provisioning a gadget can no longer fail because of a directory.
- A host that embeds the gadget host names every directory before the first
  gadget is registered.
