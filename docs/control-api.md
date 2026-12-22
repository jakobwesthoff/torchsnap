# Control API

The Control API lets external programs drive Torchsnap over a local Unix
socket. You can show and hide the launcher, set the search query, check
status, and more — all from shell scripts, automation tools, or custom
integrations.

## Enabling the Control API

The Control API is disabled by default. To enable it:

1. Open Torchsnap Settings (right-click the tray icon → Settings).
2. Navigate to the **Developer** section.
3. Toggle **Control API** on.

Once enabled, Torchsnap opens a Unix domain socket that accepts connections
immediately. Turning the toggle off closes the socket and disconnects all
clients.

## Connecting

The socket lies in Torchsnap's run directory, next to the socket of the
single instance guard:

- macOS: `~/Library/Application Support/app.torchsnap/run/control.sock`.
- Linux: `$XDG_RUNTIME_DIR/app.torchsnap/control.sock`, usually
  `/run/user/<uid>/app.torchsnap/control.sock`. Without
  `XDG_RUNTIME_DIR` it is
  `~/.local/share/app.torchsnap/run/control.sock`.
- Under a test profile: `<profile>/run/control.sock` (see "Test
  instances").

A socket path holds at most 103 bytes on macOS and 107 bytes on Linux.
When a path in the run directory is longer, for example on macOS for a
user name of more than 36 bytes, Torchsnap does not start and says so on
stderr.

The socket file has mode `0600`, read and write for your user only, from
the moment it appears at this path, whatever the umask. The server
also compares the effective user id of every connecting process with its
own and closes a connection from another user right after it is made,
before it reads a request. That client sees the connection end with no
response line. A tool that runs under `sudo` or as another user cannot
drive the launcher. The server logs the refusal as a warning.

Connect with any tool that speaks Unix sockets. Examples use `socat`, which
is available via Homebrew (`brew install socat`).

### Interactive session

```bash
socat - UNIX-CONNECT:"$HOME/Library/Application Support/app.torchsnap/run/control.sock"
```

Type JSON-RPC requests line by line. Press Ctrl-D to disconnect.

### One-shot command

```bash
SOCK="$HOME/Library/Application Support/app.torchsnap/run/control.sock"
echo '{"jsonrpc":"2.0","id":1,"method":"status"}' | socat - UNIX-CONNECT:"$SOCK"
```

## Protocol

The Control API uses [JSON-RPC 2.0](https://www.jsonrpc.org/specification)
over newline-delimited JSON:

- Each **request** is a single JSON object on one line, terminated by `\n`.
- Each **response** is a single JSON object on one line, terminated by `\n`.
- The client picks an `id` (string or number); the server echoes it in the
  response so you can match requests to responses.

### Request format

```json
{"jsonrpc": "2.0", "id": 1, "method": "show"}
{"jsonrpc": "2.0", "id": 2, "method": "query", "params": {"text": "firefox"}}
```

### Response format

Success:
```json
{"jsonrpc": "2.0", "id": 1, "result": {"ok": true}}
```

Error:
```json
{"jsonrpc": "2.0", "id": 1, "error": {"code": -32601, "message": "Method not found: foo"}}
```

## API Reference

### `show`

Make the launcher window visible. Positions it on the monitor under the
cursor, matching the behavior of the keyboard shortcut.

A `show` that arrives before the launcher is
registered (see `status`, `ready`) is queued and answers `{"ok": true}`.
The launcher shows as soon as it registers. Several early shows count
as one.

**Parameters:** none

**Response:**
```json
{"ok": true}
```

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"show"}' | socat - UNIX-CONNECT:"$SOCK"
```

---

### `hide`

Hide the launcher window without resetting it. The next show starts
with the query the launcher had.

**Parameters:** none

**Response:**
```json
{"ok": true}
```

---

### `toggle`

Toggle the launcher's visibility. If hidden, shows it. If visible,
dismisses it, which clears the query and selection like `dismiss`.

**Parameters:** none

**Response:**
```json
{"ok": true}
```

---

### `dismiss`

Hide the launcher and reset its state: the search query and the
selection are cleared.

**Parameters:** none

**Response:**
```json
{"ok": true}
```

Until the launcher window is registered, `dismiss` answers with error
`-1` ("the launcher is not ready yet"), and so does `hide`.

---

### `query`

Set the search input text. The launcher's search runs automatically
after the text is set, just as if the user had typed it.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `text` | string | yes | The search query text |

**Response:**
```json
{"ok": true}
```

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"query","params":{"text":"firefox"}}' \
  | socat - UNIX-CONNECT:"$SOCK"
```

Until the launcher window is registered, `query` answers with error
`-1` ("the launcher is not ready yet"). `ok` means the launcher took the
text. `snapshot` shows whether the search has run on it.

---

### `status`

Report the current launcher state.

**Parameters:** none

**Response:**

| Field | Type | Description |
|-------|------|-------------|
| `visible` | boolean | Whether the launcher window is currently visible |
| `focused` | boolean | Whether the launcher window is visible and the active window |
| `ready` | boolean | Whether the launcher window is registered. Until then `show` is queued and `hide`, `toggle`, `dismiss`, `query` and `snapshot` answer with error `-1` |
| `shown_count` | number | How often the launcher was shown since the app started. A script that waits for a show reads it before the command and waits for a higher value |
| `target_monitor` | null | Always `null` in this build |

`ready` is `false` from the moment the control socket
opens until the launcher window is registered, a few start steps later.
`status` answers in that window with `ready: false`, and `hide`, `toggle`, `dismiss`, `query` and `snapshot` fail with error `-1`
("the launcher is not ready yet"). `show` is the exception: it is
queued and runs when the launcher registers. A script polls `status` until `ready`
is `true`. The launcher is a panel that exists only while it is
visible, so `visible` and the window's existence are the same fact.

`ready` says the window is registered, not that it has drawn. A script
that needs the launcher to have applied a command checks with
`snapshot`.

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"status"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"visible":false,"focused":false,"ready":true,
#    "shown_count":3,"target_monitor":null}}
```

---

### `windows`

List every kind of window Torchsnap has, open or not: the launcher
(`main`), settings, developer tools, update and welcome.

**Parameters:** none

**Response:** `{"windows": [...]}`, always five entries sorted by label:

| Field | Type | Description |
|-------|------|-------------|
| `label` | string | The window's label: `devtools`, `main`, `settings`, `update` or `welcome` |
| `open` | boolean | Whether the window exists. A launcher that is fading out after a dismiss is not open |
| `focused` | boolean | Whether the window has keyboard focus. Always `false` for a window that is not open |
| `title` | string | The title the app gives the window, the same while it is closed |

The titles are `Torchsnap` (`main`), `Torchsnap Settings`
(`settings`), `Developer Tools` (`devtools`), `Software Update`
(`update`) and `Welcome to Torchsnap` (`welcome`). `devtools` is listed
as not open while the developer console is off. A script that waits for
the launcher polls until `main` has `open: true`. `status.visible` says
whether the launcher shows.

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"windows"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"windows":[
#    {"label":"devtools","open":false,"focused":false,"title":"Developer Tools"},
#    {"label":"main","open":true,"focused":false,"title":"Torchsnap"},
#    {"label":"settings","open":true,"focused":true,"title":"Torchsnap Settings"},
#    {"label":"update","open":false,"focused":false,"title":"Software Update"},
#    {"label":"welcome","open":false,"focused":false,"title":"Welcome to Torchsnap"}]}}
```

-------|------|-------------|
| `label` | string | The window's label: `main`, `settings`, `devtools`, `update` or `welcome` |
| `title` | string | Always empty |
| `visible` | boolean | Always `true`, as only open windows are listed |
| `focused` | boolean | Whether the window has keyboard focus |

A window exists only while it is open, so a hidden launcher is not
listed, and neither is a launcher that is fading out after a dismiss. A
script that waits for the launcher polls until `main` appears.

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"windows"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"windows":[
#    {"label":"main","title":"","visible":true,"focused":false},
#    {"label":"settings","title":"","visible":true,"focused":true}]}}
```

---

### `info`

Identify the running Torchsnap: its process, build, folders, tray icon
and the display. With two instances
running side by side, each with its own data folder, the answers tell
them apart.

**Parameters:** none

**Response:**

| Field | Type | Description |
|-------|------|-------------|
| `pid` | number | The process id |
| `version` | string | The app version |
| `git_hash` | string | The short git hash the app was built from |
| `data_dir` | string | The app data folder |
| `socket_path` | string | The control socket's path, in the run directory (see "Connecting") |
| `tray_id` | string | The tray icon's id, `<pid>-<n>` with the process id and a per-process counter, or `null` until the tray is shown |
| `display` | null | Always `null` in this build |

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"info"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"pid":4242,"version":"0.15.0","git_hash":"1d9cc637",
#    "data_dir":"/Users/pi/Library/Application Support/app.torchsnap",
#    "socket_path":"/Users/pi/Library/Application Support/app.torchsnap/run/control.sock",
#    "tray_id":"4242-1","display":null}}
```

---

### `snapshot`

Report what the launcher shows: the query, the results, the selection,
the gadget views, whether its content is visible and whether the search
input is the active element. Unlike `status`, the launcher answers on
the app's main thread, so the answer can take up to two seconds.

**Parameters:** none

**Response:**

| Field | Type | Description |
|-------|------|-------------|
| `query` | string | Text in the search input |
| `searching` | boolean | The last search started has not finished |
| `results` | array | The result list on screen, in display order: `source`, `id`, `title`, `subtitle` (string or null) and `icon` (`asset:<path>`, `heroicon:<name>` or `emoji:<text>`, or null) and `actions` (the filled slots, such as `primary` or `reveal`) |
| `selected_index` | number or null | Index into `results`; `null` when no list is shown, the inline view holds the selection, or nothing is selected |
| `inline_view` | object or null | The view above the results: `gadget_id` (the gadget that drew it), `view` (its key) and `title`; `null` when no gadget shows one for this query |
| `inline_view_selected` | boolean | The inline view holds the selection |
| `gadget_view` | object or null | The gadget's view shown in the result list's place: `gadget_id` (the gadget that draws it), `view` (its name) and `title` (always `null`); `null` when no view shows |
| `content_visible` | boolean | The launcher is visible and has drawn a frame since it was last shown |
| `input_focused` | boolean | The launcher is visible, its window is the active window and the search input has focus. `false` while a confirmation of a destructive action waits, as its buttons hold focus |

Right after `query`,
`searching` can still be `true`, or the results can still belong to the
previous text; poll until `searching` is `false` and `query` matches.
A script waits for the state it expects here, not on `ready` alone.
While the launcher has no window, `snapshot` answers the state the next
show starts from: the kept query and nothing else.

Errors: `-1` when the launcher window is not registered yet, `-4` when
the app's main thread does not answer within two seconds.

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"snapshot"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"query":"fire","searching":false,
#    "results":[{"source":"app-torchsnap-launcher","id":"/Applications/Firefox.app","title":"Firefox","subtitle":"/Applications/Firefox.app"}],
#    "selected_index":0,"inline_view":null,"inline_view_selected":false,"gadget_view":null,
#    "content_visible":true,"input_focused":true}}
```

---

### `view.trace`

Report the steps a gadget view's round trip took, to measure where the time
of a keystroke goes. Each step is stamped on the app's monotonic clock, so
two stamps subtract without a clock of the client's own.

The app records steps only while two switches on the **Developer** page of
Settings are on: **Control API** and **View trace** (the setting
`control_channel.view_trace`). View trace is off by default. Its row is
greyed out while the Control API is off and keeps its value then. Switching
either of the two off forgets the steps kept. A test instance turns both
on (see "Test instances"). A step is recorded whether or not a client polls: the
last 512 stay in a ring, and a call returns those after a cursor, so a
poller never receives the whole ring twice.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `since` | number | no | The `seq` of the last step the client has, or the `next` of its last answer. Without it the call returns every step in the ring |

**Response:**

| Field | Type | Description |
|-------|------|-------------|
| `events` | array | The steps after `since`, oldest first |
| `next` | number | The `seq` of the newest step recorded, or `0` before the first. Pass it as `since` in the next call |
| `dropped` | number | How many steps after `since` were pushed out of the ring before the call. `0` when the client keeps up |

A step has these fields:

| Field | Type | Description |
|-------|------|-------------|
| `seq` | number | The step's number, from 1, without gaps |
| `at_us` | number | Microseconds since the app's first step |
| `step` | string | One of the steps below |
| `version` | number | The tree version, for the steps that concern a tree. Left out otherwise |
| `query` | string | The query text, for `text_changed`, `open_sent` and `query_sent`. For the last two it is the text after the view's prefix. At most its first 256 characters are kept. Left out otherwise |
| `total` | number | `tree_received` and `prepainted`: the items the tree's first list or grid holds, in all |
| `sent` | number | `tree_received` and `prepainted`: how many of them came with the tree, the cells it can draw |
| `first`, `count` | number | `excerpt_asked`: the first item and the number of items asked |

The steps, in the order a keystroke passes them:

| Step | Where it is stamped |
|------|---------------------|
| `text_changed` | The search field reports a changed text, from a key or from `query`, before the launcher acts on it |
| `open_sent` | The launcher hands the request that opens a view to the gadget host. A view that is open takes later keystrokes as `query_sent` |
| `query_sent` | The launcher hands a new query to the open view's session |
| `lane_replied` | The task that forwards a view session's messages takes one off the gadget lane's channel, before it reaches the launcher. `version` is set for an update. This is the step on the tokio side: the time from `query_sent` to it holds the lane's queue and the gadget's WASM call |
| `tree_received` | The launcher takes an update that carries a tree, before it applies it |
| `panel_started` | The launcher starts to build the frame's view panel. It also happens for frames that show nothing new, so many of them follow one tree |
| `prepainted` | Every element of the view's tree is laid out in a frame, and the frame's paint follows (the tree's `on_frame` hook, GPUI's `on_children_prepainted`). The app has no hook after the paint, so no step says when the frame reaches the screen |
| `excerpt_asked` | The launcher asks the gadget for more items of a long list or grid, after a frame showed that the items in view are missing |

Errors: `-1` while View trace is off, with the message `the view trace is
off; turn on View trace under Settings > Developer`. Also `-1` when `since`
is not a non-negative integer, or is larger than the `next` the app would
answer. The second happens to a client that holds a cursor of an earlier run
of the app: call again without `since`.

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"view.trace","params":{"since":41}}' \
  | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"events":[
#    {"seq":42,"at_us":8812034,"step":"text_changed","query":":kiss"},
#    {"seq":43,"at_us":8812101,"step":"query_sent","query":"kiss"},
#    {"seq":44,"at_us":8861770,"step":"lane_replied","version":7},
#    {"seq":45,"at_us":8862012,"step":"tree_received","version":7,"total":212,"sent":60}],
#    "next":45,"dropped":0}}
```

`tools/bench-view` types a query, reads these steps and prints the time of
each interval.

---

### `window.open`

Open a window, or bring it forward when it is open.

**Parameters:**

| Field | Type | Description |
|-------|------|-------------|
| `id` | string | The window: a label from `windows` (`main`, `settings`, `devtools`, `update`, `welcome`) or its name in lower case (`launcher`, `console`) |
| `params` | object, optional | Only `settings` takes any: `{"section": "<id>"}`, the section to show. Without it an open window keeps its section |

**Response:** `{"ok": true}`, once the window is shown, for every
window. An unknown `id`, a window this build does not have, or a
`section` that is not a string answers `-1`, and so does a window that
was closed before it existed. `devtools` answers `-1` while the
developer console is off, with a message that ends in `the developer
console is off`. A window that GPUI could not create, or a
launcher whose native show was refused, answers `-3`. After 2 seconds
without the window shown the answer is `-4`, and the window may still
open. Opening `main` shows the launcher and counts in
`status.shown_count`.

---

### `window.close`

Close a window.

**Parameters:** `{"id": "<window>"}`, as for `window.open`.

**Response:** `{"closed": true}`, or `{"closed": false}` when the window
refused to close. A window that is not open counts as closed. Closing
`main` removes the launcher's window. Unlike `hide`, it does not keep the
query for the next show.

---

### `window.snapshot`

Report the state of an open window, in the terms of that window.

**Parameters:** `{"id": "<window>"}`, as for `window.open`.

**Response:** the window's own object. For `main` it is the answer of
`snapshot`: the two methods read the same function, so they never
differ. Error `-1` when the window is not open.

The other windows answer these fields:

`settings`:

| Field | Type | Description |
|-------|------|-------------|
| `section` | string | The page on show: `general`, `gadgets`, `appearance`, `frecency`, `website-metadata` or a gadget's id |
| `sections` | array of strings | The page ids in sidebar order. Each installed gadget with a settings page adds its id after `website-metadata` |

`update`:

| Field | Type | Description |
|-------|------|-------------|
| `state` | string | The phase, as in `update.status` |
| `step` | string or null | The failed step while `state` is `failed`, otherwise `null` |
| `title` | string | The window's heading |
| `subtitle` | string or null | The line under the heading |
| `choices` | array of strings | The button labels from left to right, for example `Skip This Version`, `Later`, `Install and Restart` |
| `primary` | string or null | The label of the default button; `null` while checking, downloading or installing |
| `releases` | number | How many releases the notes of the offer hold |
| `progress` | string or null | While downloading: a percentage such as `42%`, or megabytes such as `12.3 MB` when the download length is unknown. Otherwise `null` |

`console` (the developer console, label `devtools`):

| Field | Type | Description |
|-------|------|-------------|
| `shown` | number | Records that pass the filters |
| `total` | number | Records held |
| `missed` | number | Records dropped before the console read them, since it was opened or cleared |
| `open` | boolean | Whether records can still arrive |
| `text` | string | The text filter, in lower case |

`welcome`:

| Field | Type | Description |
|-------|------|-------------|
| `page` | number | The page on show, counted from 1 |
| `pages` | number | The number of pages, 4 |
| `heading` | string | The page's heading |
| `forward_label` | string or null | The label of the forward button; `null` on the last page |
| `can_go_back` | boolean | Whether a page precedes this one |
| `automatic_checks` | boolean | The state of the automatic update checks choice |
| `launch_at_login` | boolean or null | The state of the launch at login choice; `null` until the login item has answered |

---

### `window.screenshot`

Write a PNG of an open window, only in a build made
with the `window-screenshot` feature.

**Parameters:**

| Field | Type | Description |
|-------|------|-------------|
| `id` | string | The window, as for `window.open` |
| `path` | string | Where to write the PNG. Must be absolute |

**Response:** `{"path": "<path>"}`.

The window is drawn once more and the image comes from GPUI's own
renderer. A window that is still fading in, as the launcher does for
80 ms after it is shown, is captured once its fade-in has ended, so the
answer can come that much later. It is not a capture of the screen, so another window on top of
it, or a locked screen, does not matter. GPUI offers that render only in
its `test-support` build, so a normal build, including every release,
answers `-1` with a message that names the `window-screenshot` feature.
Build with `cargo build --features window-screenshot` (which `just
test-control` does) when you need the command. The documentation's
screenshots come from such a build.

`crates/torchsnap-architecture/` keeps the feature out of
shipped builds with two checks:

- No crate's `default` feature and no normal dependency (not a
  `[dev-dependencies]` entry) enables GPUI's `test-support` or
  `window-screenshot`.
- Of the recipes in `just/`, only `test-control` names `window-screenshot`.

---

### `update.check`, `update.install`, `update.status`

Drive and read the update window's state machine. Each
command answers with the phase as it is right after the call. A check or
an install only starts, so poll `update.status` until the phase you wait
for shows up.

- `update.check` starts a manual check.
- `update.install` installs the offered update. After a failed
  `download`, `verify`, `extract` or `install` step it runs the install
  again for the same offer. It changes nothing without an offer.
- `update.status` starts nothing.

**Response:** `{"state": "<phase>", ...}`. The states are `idle`,
`checking`, `up_to_date`, `available`, `unsupported`, `downloading`,
`installing` and `failed`. A `failed` answer has these fields:

| Field | Type | Description |
|-------|------|-------------|
| `step` | string | Where the update stopped: `check`, `download`, `verify`, `extract`, `install` or `relaunch`. "Try Again" in the window and `update.install` repeat the install after `download`, `verify`, `extract` and `install`. After `check` and `relaunch` only a new check helps |
| `message` | string | The sentence the update window shows |
| `detail` | string | The sentence, then the technical cause on the next line. The window's "Copy details" copies this text |

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"update.status"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"state":"failed","step":"download",
#    "message":"Torchsnap could not download the update from github.com. Check the internet connection and try again later.",
#    "detail":"Torchsnap could not download the update from github.com. Check the internet connection and try again later.\ndns error"}}
```

## Test instances

A program that tests Torchsnap starts the binary on a throw-away
profile, so it never touches the profile of the person running the test:

| Variable | Effect |
|----------|--------|
| `TORCHSNAP_PROFILE_DIR` | An absolute path. The settings, databases, caches and gadgets of the instance live below it (`config/app.torchsnap` with `settings.json`, `data/app.torchsnap`, `cache/app.torchsnap`, `config` and `logs`). The control socket and the single-instance endpoint lie in `run/` below it. Two profiles never share an endpoint, so their instances run side by side. A socket path is limited to 103 bytes on macOS and 107 bytes on Linux, so the profile path must leave room for `/run/instance.sock` |
| `TORCHSNAP_TEST_INSTANCE` | Any value but empty. Turns the Control API and View trace on without Settings, and registers no global shortcut, so the instance takes none from the Torchsnap you are running. Refused unless `TORCHSNAP_PROFILE_DIR` is set: the app exits with an error before it opens the settings |

Make the profile with `mktemp -d /tmp/ts-profile.XXXXXX`. The socket is
then `<profile>/run/control.sock`, the path `info.socket_path` reports. A test also needs a settings
file that keeps the instance quiet:
`{"welcome.seen_revision": 999, "updates.automatic_checks": false}` in
`<profile>/config/app.torchsnap/settings.json`.

`tests/control.rs` in the app crate does this and runs through `just
test-control`. The recipe holds a lock in the per-user temporary
directory so that two worktrees never run it at once, because the tests
start real windows.

## Socket takeover

When Torchsnap starts and finds a control socket file, a crash left it
behind: a Torchsnap that quits removes its socket before it lets the next
start become the running instance. The single instance guard has already
decided that the new process is the running one, so it removes the file
and binds its own socket directly at the path, then sets the mode to
0600. Stopping the server removes the file it bound, and only while it is
still that file.

Who may connect is decided by the kernel-reported user of each
connecting process: a connection from any user other than the one
running Torchsnap is closed before a request is read. The 0600 mode
is not what holds. The file has the default mode between the bind and
the chmod, and on macOS an inherited ACL entry can survive the chmod.

A running instance does not watch its socket file. If something deletes
the file, the Control API stays unreachable until the app restarts or
the `control_channel.enabled` setting is switched off and on.

A socket that cannot be bound is reported as an error in the log, and
the Control API stays unavailable for that run.

## Error Codes

### Protocol errors

These are returned by the JSON-RPC framing layer before any handler runs.

| Code | Meaning |
|------|---------|
| `-32700` | Parse error — the request is not valid JSON |
| `-32600` | Invalid request — missing `method` field or malformed envelope |
| `-32601` | Method not found — no handler registered for this method name |

### Application errors

These are returned by individual handlers.

| Code | Meaning |
|------|---------|
| `-1` | Invalid state: a precondition is not met (for example, the launcher window is not registered yet), a setting the call needs is off (View trace for `view.trace`, the developer console for opening `devtools`) or a required parameter is missing or invalid |
| `-3` | Internal error: an unexpected failure in the handler, such as the app shutting down or a window that GPUI could not open |
| `-4` | Unanswered: the app's main thread did not answer within two seconds; a retry can succeed |

## Multiple Clients

The Control API supports multiple simultaneous connections. Each client
operates independently — there is no shared state between connections
beyond the launcher itself.

## Scripting Examples

### Show the launcher, search, then dismiss

```bash
SOCK="$HOME/Library/Application Support/app.torchsnap/run/control.sock"

# Open a persistent connection with socat in bidirectional mode
{
  echo '{"jsonrpc":"2.0","id":1,"method":"show"}'
  sleep 0.5
  echo '{"jsonrpc":"2.0","id":2,"method":"query","params":{"text":"calculator"}}'
  sleep 2
  echo '{"jsonrpc":"2.0","id":3,"method":"dismiss"}'
} | socat - UNIX-CONNECT:"$SOCK"
```

### Check if the launcher is visible

```bash
SOCK="$HOME/Library/Application Support/app.torchsnap/run/control.sock"
VISIBLE=$(echo '{"jsonrpc":"2.0","id":1,"method":"status"}' \
  | socat - UNIX-CONNECT:"$SOCK" \
  | jq -r '.result.visible')

if [ "$VISIBLE" = "true" ]; then
  echo "Launcher is visible"
else
  echo "Launcher is hidden"
fi
```
