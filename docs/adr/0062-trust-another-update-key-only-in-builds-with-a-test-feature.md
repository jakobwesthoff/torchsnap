# 62. Trust another update key only in builds with a test feature

Date: 2026-09-24

## Status

Accepted

## Context

An update replaces the whole app, so a mistake in this part of Torchsnap is
expensive. We want to try the complete way on a Mac before a release: the
app finds a new version, downloads it, installs it and starts again.

A real update is protected against exactly what such a rehearsal has to do
(ADR 60). The archive has to be signed with the updater key, which nobody
should need for a test. The feed has to come over https, but the one of the
rehearsal is served by a small server on the same Mac. And the new app has
to be signed by the same developer, while the test builds are signed ad hoc,
without a certificate.

A released Torchsnap must not be talked out of any of these checks, for
example by an environment variable.

## Decision

**Only a build with the Cargo feature `test-update-trust` can relax the
checks.** The feature is off by default, and no release recipe turns it on.
With it:

- the app trusts the key in the environment variable
  `TORCHSNAP_UPDATE_PUBKEY` in place of the built-in one,
- feed and archive may also come from `http://127.0.0.1`,
- the new app may have any valid signature, also an ad hoc one.

Without the feature, the code that reads this variable isn't compiled at
all. So the name of the variable does not appear in the program.

**Every release build is checked for that name.** `tools/verify-bundle`
searches the finished program for it and fails when it is there. So a
release can't ship with the feature by mistake.

The check looks at the program. It would also have been possible to forbid
the feature in every build with Cargo's release profile. But then the
rehearsal could not run with a program that is optimized like the released
one.

## Consequences

- `tools/update-rehearsal` tries an update on a Mac without the updater key
  and without touching the installed Torchsnap. `docs/releasing.md`, "Trying
  an update on this Mac", describes it.
- A build with the feature trusts any key that somebody puts into its
  environment.
- The released program itself can't be used for the rehearsal.
