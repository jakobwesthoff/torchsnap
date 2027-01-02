# 74. Drive the running app over the control channel

Date: 2026-10-23

## Status

Accepted

Amended by [217. Let programs press keys and run entries over the control channel](0217-let-programs-press-keys-and-run-entries-over-the-control-channel.md): programs can also act in the launcher, and after a `run` that gave no answer a second try can repeat the action.

## Context

The benchmarks and the integration tests start the real Torchsnap binary
and watch what it does. They show the launcher, type a search, open the
settings and take pictures of windows, and no person sits at the keyboard.
So another program needs a way to tell the running app what to do, and to
read what it shows.

Such a way in also has to be guarded. Whoever reaches it can steer the
launcher of the person at the machine.

## Decision

Other programs drive Torchsnap over the control channel: a server inside
the app that listens on a Unix socket and answers JSON-RPC requests. The
setting **Control API** switches it on, and it is off by default. The
server is the crate `torchsnap-control`.

**Methods.** A client drives the launcher with methods such as `show` and
`query`. The `window.*` methods take the name of a window and open it,
close it, read its state or write a picture of it. The picture,
`window.screenshot`, needs a build made for it (ADR 76).

A part of the app can add methods of its own, as the updater does with
`update.check`. They live next to the code that answers them. The server
asks the app for every method it does not know itself, through
`ControlHost::command`.

**State.** A test has to know when it can go on. `status` therefore says
whether the launcher can be driven yet, and how often it was shown since
the start. A test that waits for the launcher compares that count with the
one it read before. `status` does not say which monitor the launcher is on.

**Errors.** A method that fails answers with a JSON-RPC error. Its code
tells apart a request that does not fit the current state, a failure inside
the app and a launcher that did not answer in time. After the last one, a
second try can succeed.

**Who may connect.** Only processes of the user who runs Torchsnap are
served. The server asks the kernel for the user of each connecting process
and closes the connection of any other user before it reads a request. This
check is the protection. The socket file also gets mode 0600, but only
after it exists, so the mode alone would leave a gap.

**The socket file.** When the server starts, the app holds the lock that
makes it the one instance that serves (ADR 152). A file at the socket's path
is then a leftover, and the server removes it. When the server stops, it
removes the path only while it still holds the file it created. An app
that quits gives up the lock shortly before its process ends. The next one
may listen by then, and a plain remove would delete its socket.

## Consequences

- While the control channel is on, every process of the same user can
  drive the app.
- The server does not watch its socket file. When something deletes the
  file, the channel cannot be reached until the app restarts or the setting
  is switched off and on. When the server cannot create the socket, the app
  runs on without the channel and logs an error.
- The [Control API](https://docs.torchsnap.app/control-api/) pages of the
  docs site describe every method, its reply and the error codes. A change
  of a method changes them too.
