# 39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools

Date: 2026-11-17

## Status

Accepted

Amends [3. Keep settings in one store that announces every change, and migrate old keys while the file is read](0003-keep-settings-in-one-store-that-announces-every-change-and-migrate-old-keys-while-the-file-is-read.md)

Amends [13. Coalesce a gadget's settings changes and drain them through one handler without a lost wakeup](0013-coalesce-a-gadget-s-settings-changes-and-drain-them-through-one-handler-without-a-lost-wakeup.md)

Amended by [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md): core also writes `enabled.<id>`, when it turns a crashed gadget off.

Amended by [48. Draw large collections, grids, details and images in launcher views](0048-draw-large-collections-grids-details-and-images-in-launcher-views.md): a gadget gets two of the image pool's three threads, and a picture that decodes for 15 seconds counts as hung.

Amended by [91. Keep one status record per gadget in the host and offer it as a watch channel](0091-keep-one-status-record-per-gadget-in-the-host-and-offer-it-as-a-watch-channel.md): the adapters read one status record per gadget from a watch channel, and `HostServices::emit` is gone.

Amended by [95. Return a handle from a port call that opens something with a lifetime](0095-return-a-handle-from-a-port-call-that-opens-something-with-a-lifetime.md): a port call that opens a search or a view returns a handle, which ends it when dropped.

Amended by [96. Name where an icon comes from by its type on the wire, in the manifest and in the host](0096-name-where-an-icon-comes-from-by-its-type-on-the-wire-in-the-manifest-and-in-the-host.md): an icon's type says whether it came from the host's icon cache, and `LauncherPort::is_host_icon` is gone.

Amended by [106. List and open applications and settings panes through one interface](0106-list-and-open-applications-and-settings-panes-through-one-interface.md): applications and settings panes open through the interface `launchables`, within the deadline of the gadget's call.

Amended by [142. Place each module of the app by who uses it, with one layout for every window](0142-place-each-module-of-the-app-by-who-uses-it-with-one-layout-for-every-window.md): `LauncherJobs` and `OpenerJobs` are services in `services/`, not structs in `models/`.

Amended by [143. End every call the user starts in one place and call its failure fail](0143-end-every-call-the-user-starts-in-one-place-and-call-its-failure-fail.md): every port call that takes its time blocks and runs on a `BlockingPool`, and work the user asked for is awaited in a detached task.

Amended by [145. Tell the user what did not work and why in one sentence](0145-tell-the-user-what-did-not-work-and-why-in-one-sentence.md): the footer reads "<title>: Could not run the action: a background task failed".

## Context

In the GPUI build (ADR 33) all UI state lives on the main thread and is
`!Send`, while core runs on tokio threads and calls the host
synchronously through `ShellServices` and `ControlHost`. Core's types are
concrete structs, so a window or model built directly on them cannot be
tested without starting core.

Settings had two writers in the Tauri build: the frontend wrote the
store and raised an event per write, and core reacted to each event.
Several components save the same store, and the saves must not interleave.

GPUI gives async quit hooks 200 ms and then cuts them.

`MainThread::ask` must not run on the GPUI foreground, since the
foreground would wait for the closure it has queued for itself. The
platform check `torchsnap_platform::is_main_thread` answers false on
every thread outside macOS, so an `ask` on the foreground there would
block it for the full 2 s timeout. In tests it never matches either: GPUI's
foreground is not the process's main thread in tests, as each
`#[gpui::test]` has a foreground of its own on the test's thread, and
`cargo test` runs tests on several threads.

Core's shortcut reactor called `ShellServices::register_shortcuts` inside
an async task. The GPUI adapter answers that call with `ask`, so a tokio
worker waited up to 2 s while the foreground was busy. On a timeout the
adapter reported every shortcut as refused, although the registrations of
the previous round still worked.

### Windows and blocking calls

Models reach core through `call` and `call_blocking`, and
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

Two crossings, each in one place of `torchsnap-app/src/bridge/`:

- `MainThread` carries closures from any thread to the GPUI
  foreground. `post` does not wait. `ask` waits up to 2 s; on a
  timeout its queued closure is cancelled and skipped. From quit on,
  `ask` fails and `post` drops its closure. `MainThread::recording()`
  gives tests a queue they drain themselves.
- `pump` feeds a stream into a model on the foreground, and a source
  that produces bursts batches them itself, as the console's collector
  does; `call` and `call_blocking` run work on core's runtime.
  The model keeps each returned task, so dropping the model ends its
  streams and aborts its calls.

Whether the caller is the GPUI foreground belongs to the bridge.
`MainThread` records the id of the thread that created it (`start` runs
inside GPUI's `run` closure, `recording()` on a test's thread), and
`is_current` and the guard in `ask` compare against that id. An `ask` on
the foreground fails at once with `OnMainThread` on every platform. No
process-wide thread id exists, and no function answers the question for
the whole process. A `recording()` queue counts the thread that created
it as its foreground, so tests that run in parallel each have their own
and need no stub. Whether the caller is AppKit's main thread stays in the
platform crate as a macOS-only function. The macOS services use it in
debug assertions that blocking calls stay off that thread. No other
crate calls it, and no stub exists for other platforms.

`ask` is called from the blocking pool or from a plain thread. It is not
called from an async task or from the foreground. No debug assertion
enforces this: `tokio::task::try_id()` returns an id inside
`spawn_blocking` as it does inside an async task (measured on tokio
1.54.1), and tokio has no other public way to tell the two apart.

Each model reaches core through one port trait (`SettingsPort`,
`GadgetsPort`, ...) that takes and returns plain data. `adapters/`
implements the ports over core and is the only module that names core
handle types; `test_support/` has a fake per port.

Two models have no port: the maintenance model holds core's
`FrecencyStore` and `WebsiteMetadataService`, and the welcome window's
model holds `WelcomeState` of `torchsnap-updates`. Their tests run over stores in a temporary
directory and over a real `WelcomeState`. Both are built where the other
adapters are, in `adapters/core.rs`, and handed to the model at start. A
model over a core handle that needs no fake may name the handle, with an
`#[expect(clippy::disallowed_types)]` that states this.

`SettingsModel` is the only writer of the user's changes in the app. Core
writes its own keys (`updates.*`, the gadget settings strip, the welcome
flag, the defaults) through the same save, which `FileSettingsStore`
serialises. A `set` changes
its mirror and notifies at once. The store gets the value through one
ordered writer: the latest value per key, written after 150 ms without
a new `set`, at most one write at a time, one save per write, then one
announcement per key. A window close and quit write at once. Each
write carries a tag: the store announces each key under the tag of the
write that asked for the announcement, and the model recognises its own
announcements by the tags it remembers per key, not by their values. A
failed save keeps the mirror, emits
`SettingsSaveFailed` and stays readable as `save_failure` until a write
of the model succeeds, which emits `SettingsSaved`. The store keeps the
values in memory, so the next save writes them. A save is tried again by
the next change, by `retry_save` and at quit. The quit write carries the
values of the running drain only while its job has not written them, of a
lost drain and of the queue, the queue winning. A drain job that starts
after it writes nothing. The quit write leaves out the values a job has
written, so a write of another component to the same key in between
stays. With nothing to carry it still writes while a save has failed and
after a job whose save failed, which saves the whole store, but not when
the running job's save succeeded.
Each value handed to a drain is remembered with the value the store held
for its key at that moment. A value of a lost drain is handed out again,
and written at quit, only while the store still holds that value or the
value itself; any other value was stored from elsewhere in the meantime,
possibly with its announcement still on the way, and stays. At quit, a
drain whose job has not started has not touched the store, so its values
win over the store as the queue does, except the ones carried over from a
lost drain, which are compared. A job that died inside the write may have
stored its values, so all of them are compared. A write from elsewhere
that restores exactly the remembered value goes unnoticed, and so does
one that lands between a drain's hand-out and its job's write, or between
the quit's read of the store and its write.
The values of a drain whose job was lost are kept apart from the queue
and sent with the next write. A reload after a lag of the subscription
drops them, since the store may hold newer values, and `save_failure`
stays set, so a Retry can succeed although the reverted value was never
saved.

There is no call to switch a gadget on or off. The switch writes
`enabled.<id>` through `SettingsModel`; `GadgetsModel` reads it there.

Host events (`HostServices::emit`) go to a broadcast channel that the
models pump. A gadget's global shortcut runs its handler on core's
blocking pool, never on the main thread.

Core's shortcut reactor runs each registration on the blocking pool and
awaits it, so registrations stay serial and signals that arrive meanwhile
coalesce into one more.

`ShellServices::register_shortcuts` returns `Result`. `Err` means the host
could not carry the request out. The outcome is unknown, because a
closure that had started when the `ask` timeout fired still runs to its
end. Core then treats each key by what it knows:

- A key whose shortcut equals the one of the last answered registration
  keeps the state it had.
- A key that is new or changed shows the failure as its rejection.
- The round's own planning problems (missing, invalid, taken) stay.

After such a round the reactor runs one more registration without a
signal. That retry is not retried; the next signal starts over. A round
during quit fails at once, so its retry fails at once too. When the retry
fails as well, the state shown can differ from what the OS holds until
the next change of a shortcut setting.

Quit runs one synchronous shutdown in the quit observer's body: the
closing state, the settings writer's last write, core's shutdown
(website metadata, gadgets, the control socket) and the release of the
single-instance endpoint.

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
  in `torchsnap_gadget_services::host_api::host`), counted from the start of its job on the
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
  their reason: the awaits of model futures. The
  list has no opener entries.
- The launcher view owns the task of an icon load, which starts its job
  when first polled, so a launcher that closes before that starts no
  decode. An action runs in a task the launcher does not own, and its
  result is applied in two parts. A `Dismiss` is applied only while the
  launcher that ran the action is still the open one. The footer text is
  dropped with the launcher view.

### The image pool

- The read and decode of an image that a gadget or a website supplied runs
  on the image pool, `ImagePool::shared()` in `torchsnap_gadget_services::images`: a runtime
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

- Every crossing between tokio and the foreground goes through two
  files, and a model test runs on fakes without core.
- A gadget receives rapid changes of one setting once, with the final
  value, about 150 ms after the last change. A change made less than
  150 ms before a crash is lost; quit writes it.
- Quit blocks the main thread until every gadget is disabled.
- A shortcut registration no longer holds a tokio worker while it waits
  for the foreground.
- When the host does not answer a registration in time, a shortcut that
  did not change keeps its state in Settings instead of showing as
  refused, and one more registration follows. After a failed retry,
  Settings can show a state that differs from what the OS holds until
  the next change of a shortcut setting.
- Nothing checks at run time that `ask` stays off async tasks. A call
  from one blocks a tokio worker for up to 2 s.
- A new model that reaches core adds its port, its adapter and its fake.
  Three structs wrap calls of a port or platform trait on core's
  blocking pool and take a `BlockingPool` instead of adding a model of
  their own with a fake of core: `LauncherJobs` (the `LauncherPort`),
  `LoginItemModel` (the platform's `LoginItem`) and `OpenerJobs` (the
  platform's `Opener`). The two models without a port are named above.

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
