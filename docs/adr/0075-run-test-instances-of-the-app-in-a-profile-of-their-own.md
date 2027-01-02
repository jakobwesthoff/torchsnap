# 75. Run test instances of the app in a profile of their own

Date: 2026-10-23

## Status

Accepted

## Context

Tests and benchmarks start the real Torchsnap binary, often on the machine
of a developer who uses Torchsnap as well. Such a test instance must not
read or change that person's settings, clipboard history or other data. It
also has to run while their own Torchsnap is running.

Without further measures, a second start uses the same directories. It
finds the running app there, hands its launch over to it and ends (ADR 152).

## Decision

A test instance runs in a profile of its own: one directory for the
settings, data, cache, logs and sockets that otherwise lie in the
directories of the system. Two environment variables set it up.

**`TORCHSNAP_PROFILE_DIR`** names that directory. The app then keeps its
files below it:

- `settings.json` in `config/app.torchsnap/`
- the databases and the installed gadgets in `data/app.torchsnap/`
- the compiled code of the gadgets in
  `cache/app.torchsnap/compile-cache/`
- the log and the crash report in `logs/`
- the sockets, and the lock that makes an instance the only one, in `run/`

Because the lock is in there too, each profile has an instance of its own,
and several run side by side. The path must be absolute. A relative one
would depend on the directory the process happens to start in, so the app
refuses it.

**`TORCHSNAP_TEST_INSTANCE`** marks the instance as one that a program
drives. It turns on the control channel, over which tests drive the app
(ADR 74), as nobody is there to open the settings. It also keeps the
instance from registering global shortcuts, which would take them from the
developer's own Torchsnap.

The app refuses the second variable without the first. Otherwise it would
turn on the control channel in the user's own profile, and any test could
then drive their launcher. It does so before it opens the settings and
before it looks for a running instance. So such a start does not reach a
Torchsnap of the user that runs already.

The integration tests in `crates/torchsnap-app/tests/control.rs` start each
instance this way, on a temporary profile.

## Consequences

- A tool or test that prepares a profile writes its settings to
  `<profile>/config/app.torchsnap/settings.json` before the start.
- A profile needs a short path, such as one below `/tmp`. Its sockets lie
  inside it, and the system limits the length of a socket's path.
- The home directory stays the real one, as the app looks up the user's
  applications there. What the app does outside its own directories, such
  as the entry for the start at login, is not part of the profile.
- Test instances share the screen with everything else. Their windows and
  their menu bar icon appear on it. The integration tests are therefore
  ignored in a normal test run, and `just test-control` holds a lock so
  that only one run goes at a time.
- The docs site describes both variables under
  [Test instances](https://docs.torchsnap.app/control-api/#test-instances).
