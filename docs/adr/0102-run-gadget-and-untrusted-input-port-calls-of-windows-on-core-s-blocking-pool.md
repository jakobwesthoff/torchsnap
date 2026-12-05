# 102. Run gadget port calls of windows on core's blocking pool and untrusted image decodes on a pool of their own

Date: 2026-11-17

## Status

Accepted

Amended by [106. Run every opener call of windows on core's blocking pool](0106-run-every-opener-call-of-windows-on-core-s-blocking-pool.md)

Amends [90. Cross threads through a main-thread queue and reach core through one port per model](0090-cross-threads-through-a-main-thread-queue-and-reach-core-through-one-port-per-model.md)

## Context

ADR 90 says models reach core through `call` and `call_blocking`, and
that a gadget's global shortcut runs on core's blocking pool. Windows may
not use `crate::bridge`, so three window paths called blocking ports on
GPUI's background executor instead: the launcher's `execute` (gadget
code), the launcher's icon read and decode (bytes a gadget supplied) and
the welcome's login item calls. GPUI's macOS dispatcher runs background
tasks without catching a panic, so a panic in one of them aborts the app.
On core's pool the same panic ends as `BridgeError::TaskFailed`.
`GadgetHost::execute` also expects a thread with a current Tokio runtime,
which a GPUI background thread has not.

Decoding a picture that a gadget or a website supplied runs code that can
take very long on a hostile input, and a thread cannot be interrupted. On
core's pool a decode that never ends holds a thread that gadget calls need.

## Decision

- A port call that a window starts and that can run gadget code runs on
  core's blocking pool through a model or a struct in `models/` that holds
  a `BlockingPool`. The launcher uses `LauncherJobs`; the welcome uses
  `LoginItemModel`.
- The read and decode of an image that a gadget or a website supplied runs
  on the image pool, `ImagePool::shared()` in `torchsnap-core`: a runtime
  of its own with two threads of 8 MiB stack. It holds at most 64 jobs,
  running and queued, and refuses more at once. The launcher's icons
  (`LauncherJobs::icon`), the gadget icons of Settings
  (`GadgetsModel::icon_image`) and the decode of a website's favicon in the
  website metadata service use it. Pictures the app ships are decoded
  elsewhere.
- A panic or a lost job is `BridgeError::TaskFailed`; a job the image pool
  refuses is `BridgeError::PoolFull`. For an action the launcher's footer
  shows "<title> failed: a background task failed"; for an icon the row
  shows the fallback icon; for the login item the switch goes back to its
  earlier state and the model keeps the error.
- An icon job answers within 15 seconds of its submission, queue time
  included, or the row shows the fallback icon. A job that a thread had
  been running for 2 seconds by then hangs on its picture: the icon stays
  failed and is not submitted again, at any size for a gadget icon of the
  settings page. A job that never left the queue, that started less than 2
  seconds before the deadline, or that the pool refused, is asked for
  again: at the next request of the launcher's visible rows, and for a
  gadget icon of the settings page after 60 seconds. The launcher shows the
  fallback icon for such a row meanwhile, and drops the load of a row that
  left the view. A job that ends as the deadline fires gives its answer.
  The sizes of one gadget icon are decoded one after the other, so the same
  bytes take one thread at a time.
- An icon in the host's icon cache, which only the host writes, decodes on
  core's pool. `LauncherPort::is_host_icon` tells them by path, without
  file system access, and every other path decodes on the image pool.
- A favicon decode that a thread had been running for 2 seconds and that
  does not end within 10 seconds hangs on its bytes: the favicon is never
  decoded again in the process, the lookup does not try another favicon
  path of the site, and the domain settles without a favicon. A decode that
  never left the queue in 10 seconds, that started less than 2 seconds
  before, or that the pool refuses, leaves the favicon out of the lookup
  result without caching that: the service keeps the result in memory for
  60 seconds, serves it without a network request, and the store decodes
  nothing in that time. The store reads the format from the first bytes
  before it asks the pool, so an SVG is stored at any time. A picture
  beyond 1024 pixels a side, or that needs more than 64 MiB, fails its
  decode and is stored as downloaded, and the launcher refuses it.
- Files under `src/windows/` do not start GPUI background tasks
  (`background_spawn`, `background_executor().spawn`) except the ones
  `tests/architecture.rs` lists with their reason: the three `Opener`
  calls, the awaits of model futures, and the emblem rasteriser.
- The launcher view owns the task of an icon load, which starts its job
  when first polled, so a launcher that closes before that starts no
  decode. An action runs in a task the launcher does not own, and its
  result is applied in two parts. A `Dismiss` is applied only while the
  launcher that ran the action is still the open one. The footer text is
  dropped with the launcher view.

## Consequences

- `GadgetHost::execute` runs on a thread with a Tokio runtime, as its
  documentation requires.
- A job that already started runs to its end after its caller is gone,
  and its result is discarded. A job that no thread has taken is
  cancelled: it never runs, drops what it captured at once and gives its
  place in the pool back. An empty shell of it stays in the pool's queue
  until a thread pops it.
- A decode that never ends keeps its image pool thread until the app
  restarts. While two such decodes run, every later image from a gadget or
  a website falls back after 15 seconds, and icons the host made are not
  affected. The pool's count of 64 includes running jobs; a cancelled job
  that no thread has taken gives its place back at once. Two decodes that
  hang and 62 queued jobs that still wait fill the pool, and the pool
  refuses jobs while they wait. A refusal is not kept as a failure: the
  launcher and the settings page ask again, and the pool takes jobs again
  once places are free.
- One source with two inputs that hang the decoder takes both threads and
  disables the pool for the process: a gadget that lists two such icons, or
  a site that serves two such favicons, is enough. The app has to be
  restarted to get image decoding back. Remembering the hanging pictures
  only stops a third and later submission of the same bytes.
- A decode that starts less than 2 seconds before its deadline is not told
  from a slow one: it counts as unavailable and is asked for again. On a
  busy pool, where jobs wait in the queue until shortly before their
  deadline, one input that hangs the decoder can therefore take both
  threads.
- A gadget's blocking website lookup waits for a favicon decode: at most
  10 seconds per decode. A lookup stops at the first favicon that hangs the
  decoder, so one lookup costs one wait of 10 seconds and one image pool
  thread; the second site that serves such a favicon takes the other. A
  wait that ends on a job still in the queue stalls the store for 60
  seconds, and the lookups in that time wait for nothing.
- A `Dismiss` that arrives after its launcher closed no longer closes the
  launcher shown next or clears the query a hide kept.
