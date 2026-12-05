# 92. Run gadget, untrusted-input and opener calls of windows on core's blocking pools

Date: 2026-11-17

## Status

Accepted

Amended by [102. Draw large collections, grids, details and images in launcher views](0102-draw-large-collections-grids-details-and-images-in-launcher-views.md)

Amends [86. Cross threads through a main-thread queue and reach core through one port per model](0086-cross-threads-through-a-main-thread-queue-and-reach-core-through-one-port-per-model.md)

## Context

ADR 86 says models reach core through `call` and `call_blocking`, and
that a gadget's global shortcut runs on core's blocking pool. Windows may
not use `crate::bridge`, so window paths called blocking ports on GPUI's
background executor instead: the launcher's `execute` (gadget code), the
launcher's icon read and decode (bytes a gadget supplied), the welcome's
login item calls and the calls to the platform's `Opener` (the launcher's
"Show file", the update window's links, the links of settings pages, the
emblem link of the General page and its Acknowledgements button). GPUI's
macOS dispatcher runs background tasks without catching a panic, so a panic in one of them aborts the app.
On core's pool the same panic ends as `BridgeError::TaskFailed`.
`GadgetHost::execute` also expects a thread with a current Tokio runtime,
which a GPUI background thread has not.

The macOS opener waits for `/usr/bin/open` to exit, and nothing documents
how long that takes. A path on a hard-mounted network volume that does
not answer can hold the path check without a bound. A job whose open(1)
does not return holds a thread of core's blocking pool, and every further
click on such a link or path holds another.

Decoding a picture that a gadget or a website supplied runs code that can
take very long on a hostile input, and a thread cannot be interrupted. On
core's pool a decode that never ends holds a thread that gadget calls need.

## Decision

### Calls on core's blocking pool

- A port call that a window starts and that can run gadget code runs on
  core's blocking pool through a model or a struct in `models/` that holds
  a `BlockingPool`. The launcher uses `LauncherJobs`; the welcome uses
  `LoginItemModel`.
- Every call of a window to the platform's `Opener` (`open_url`,
  `open_path`, `reveal_path`) runs on core's blocking pool through
  `OpenerJobs` in `models/`, which holds a `BlockingPool`.
- A failure of the opener, a panic in it and a lost job are logged as one
  warning by `OpenerJobs` ("cannot open <link>", "cannot open <path>" or
  "cannot show <path>", then the cause). No window shows a message for
  them.
- Each opener call waits for the system at most 30 seconds (`OPEN_TIMEOUT`
  in `torchsnap_host_api::host`), counted from the start of its job on the
  pool, so time in the pool's queue does not count. At that point the
  platform's opener ends open(1) and its process group, and the call fails
  with the warning above, whose cause reads "open did not finish in time
  and was stopped". Nothing cancels a call earlier.
- The built-in gadgets App Launcher (open and reveal an app) and System
  Settings (open a pane) give their opens the same bound, counted from the
  open. Their time-out reaches the launcher's footer as the action's
  failure.
- `OpenerJobs::reveal_nearest` looks for the nearest path that exists
  (the Developer page's log file may not exist yet) in the job itself.
  That look has no bound, since there is no process to end.
- A panic or a lost job is `BridgeError::TaskFailed`; a job the image pool
  refuses is `BridgeError::PoolFull`. For an action the launcher's footer
  shows "<title> failed: a background task failed"; for an icon the row
  shows the fallback icon; for the login item the switch goes back to its
  earlier state and the model keeps the error.
- Files under `src/windows/` do not start GPUI background tasks
  (`background_spawn`, `background_executor().spawn`) except the ones
  `BACKGROUND_ALLOWLIST` in
  `crates/torchsnap-architecture/tests/architecture/modules.rs` lists with
  their reason: the awaits of model futures and the emblem rasteriser. The
  list has no opener entries.
- The launcher view owns the task of an icon load, which starts its job
  when first polled, so a launcher that closes before that starts no
  decode. An action runs in a task the launcher does not own, and its
  result is applied in two parts. A `Dismiss` is applied only while the
  launcher that ran the action is still the open one. The footer text is
  dropped with the launcher view.

### The image pool

- The read and decode of an image that a gadget or a website supplied runs
  on the image pool, `ImagePool::shared()` in `torchsnap-images`: a runtime
  of its own that runs three jobs at once on threads of 8 MiB stack. It holds
  at most 64 jobs, running and queued, and refuses more at once. Each source
  of pictures has a share (`ImagePool::spawn_for` with a `DecodeSource`): a
  gadget by its id, a website's favicon by its host. The launcher learns a
  stored favicon's host from the favicon store, which records it when it
  stores the favicon or the metadata cache names it; a favicon the store
  has not learned in this process takes a share of its stored file. A
  gadget runs two jobs at once and a website one. A source holds at most 8
  jobs waiting; its ninth is refused. Every job, favicons included, counts as hung once it has run
  for 15 seconds itself; time in the queue does not count. The pool judges
  its running jobs on every submit, every end of a job and whenever a
  waiter's deadline passes (`ImagePool::check_overdue`); no waiter marks a
  job by its source. A hung job's turn goes to the next waiting job, which
  runs on a thread of its own, for up to 6 hung jobs. A hung job keeps its
  place until it ends. A gadget whose two places both hold hung jobs loses
  its waiting jobs and gets no new job until one of them ends or the gadget
  starts again (its hung jobs then leave its places and run on). A
  website's waiting jobs run once its hung one ends. The pool sets a
  `Pictures` host note on the gadget's card: with one hung job, "A picture
  has been decoding for over 15 seconds. Until it ends, the gadget's
  pictures decode one at a time."; with both places hung, "Two pictures
  have been decoding for over 15 seconds. The gadget gets no pictures
  until one of them ends or you turn the gadget off and on."; the note is
  cleared when the last hung job ends. The pool logs one warning that
  names the limit of 6 when a hung job finds no replacement left, and
  that job keeps its thread's turn. The launcher's icons
  (`LauncherJobs::icon`), the gadget icons of Settings
  (`GadgetsModel::icon_image`) and the decode of a website's favicon in the
  website metadata service use it. Pictures the app ships are decoded
  elsewhere.
- An icon job answers within 15 seconds of its submission, queue time
  included, or the row shows the fallback icon. A job that a thread had
  been running for 2 seconds by then hangs on its picture: the icon stays
  failed and is not submitted again, at any size for a gadget icon of the
  settings page. The view remembers this for the picture; the pool counts
  the job as hung only by the rule above. A job that never left the queue,
  that started less than 2 seconds before the deadline, or that the pool
  refused, is asked for again: at the next request of the launcher's
  visible rows, and for a gadget icon of the settings page after 60
  seconds. The launcher shows the fallback icon for such a row meanwhile,
  and drops the load of a row that left the view. A job that ends as the
  deadline fires gives its answer. The sizes of one gadget icon are decoded
  one after the other, so the same bytes take one thread at a time.
- An icon in the host's icon cache, which only the host writes, decodes on
  core's pool. `LauncherPort::is_host_icon` tells them by path, without
  file system access, and every other path decodes on the image pool.
- A favicon decode that a thread had been running for 2 seconds and that
  does not end within 10 seconds hangs on its bytes: the favicon is never
  decoded again in the process, the lookup does not try another favicon
  path of the site, and the domain settles without a favicon. The pool
  counts the job as hung by the 15 second rule above, like any other. A
  decode that
  never left the queue in 10 seconds, that started less than 2 seconds
  before, or that the pool refuses, leaves the favicon out of the lookup
  result without caching that: the service keeps the result in memory for
  60 seconds, serves it without a network request, and the store decodes
  nothing in that time. The store reads the format from the first bytes
  before it asks the pool, so an SVG is stored at any time. A picture
  beyond 1024 pixels a side, or that needs more than 64 MiB, fails its
  decode and is stored as downloaded, and the launcher refuses it.

## Consequences

- `GadgetHost::execute` runs on a thread with a Tokio runtime, as its
  documentation requires.
- A job that already started runs to its end after its caller is gone,
  and its result is discarded. A job that no thread has taken is
  cancelled: it never runs, drops what it captured at once and gives its
  place in the pool back. Its entry stays in its source's queue until its
  turn comes or the source submits again, and counts against neither.
- A decode that never ends keeps its image pool thread until the app
  restarts. A gadget holds at most two threads that way, a website one,
  since the next job of a source waits for a free place. After 15 seconds
  the pool runs other jobs on replacement threads, up to 6; 9 hung jobs (6
  replaced, then 3 that keep their turns) stop the pool until one of them
  ends, for example the favicons of 9 sites that one page lists. Icons the host made
  are not affected. The pool's count of 64 includes running jobs. A
  refusal is not kept as a failure: the launcher and the settings page ask
  again, and the pool takes jobs again once places are free.
- A gadget whose two places hold hung decodes shows the fallback for
  every later picture until one of them ends or the gadget starts again,
  also for pictures that would decode.
- A gadget's blocking website lookup waits for a favicon decode: at most
  10 seconds per decode. A lookup stops at the first favicon that hangs the
  decoder, so one lookup costs one wait of 10 seconds and one image pool
  thread; the second and third site that serve such a favicon take the
  other two. A
  wait that ends on a job still in the queue stalls the store for 60
  seconds, and the lookups in that time wait for nothing.
- A `Dismiss` that arrives after its launcher closed no longer closes the
  launcher shown next or clears the query a hide kept.
- An opener job ends at most `OPEN_TIMEOUT` after it started.
- A second open while one waits runs as a job of its own with its own
  bound.
- Ending open(1) ends only the wait: a link or file that LaunchServices
  already has may still open after the warning.
- An open(1) stuck in the kernel, such as in the path check on an
  unresponsive network mount, dies only when that call returns. A thread
  of its own outside the pool reaps it.
