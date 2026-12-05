# Control API

The Control API lets external programs drive Torchsnap over a local Unix
socket. You can show and hide the launcher, set the search query, check
status, and more — all from shell scripts, automation tools, or custom
integrations.

## Enabling the Control API

The Control API is disabled by default. To enable it:

1. Open Torchsnap Settings (right-click the tray icon → Settings).
2. Navigate to the **General** section.
3. Toggle **Control API** on.

Once enabled, Torchsnap opens a Unix domain socket that accepts connections
immediately. Turning the toggle off closes the socket and disconnects all
clients.

## Connecting

The socket is located in the Torchsnap application data directory:

| Platform | Path |
|----------|------|
| macOS | `~/Library/Application Support/app.torchsnap/control.sock` |
| Linux | `~/.local/share/app.torchsnap/control.sock` (XDG default) |

The socket file has mode `0600`, read and write for your user only, from
the moment it appears at this path, whatever the umask.

Connect with any tool that speaks Unix sockets. Examples use `socat`, which
is available via Homebrew (`brew install socat`) or most Linux package
managers.

### Interactive session

```bash
socat - UNIX-CONNECT:"$HOME/Library/Application Support/app.torchsnap/control.sock"
```

Type JSON-RPC requests line by line. Press Ctrl-D to disconnect.

### One-shot command

```bash
SOCK="$HOME/Library/Application Support/app.torchsnap/control.sock"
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

In the GPUI build a `show` that arrives before the launcher is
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

Hide the launcher window. The search query, selection, and any active
gadget view are cleared when the window loses focus.

**Parameters:** none

**Response:**
```json
{"ok": true}
```

---

### `toggle`

Toggle the launcher's visibility. If hidden, shows it. If visible,
dismisses it — clearing the query and selection, just like pressing
Escape. This matches the behavior of the global keyboard shortcut.

**Parameters:** none

**Response:**
```json
{"ok": true}
```

---

### `dismiss`

Hide the launcher and reset its state — clears the search query,
selection, and any active gadget view. This matches the behavior of
pressing Escape in the launcher.

**Parameters:** none

**Response:**
```json
{"ok": true}
```

When the launcher's frontend is not connected, `dismiss` answers with
error `-1` ("launcher frontend is not connected") and leaves the
launcher as it is; `hide` still hides it. `ok` means the reset was
handed to the launcher's page; while that page reloads, a reset can
still be lost.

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

When the launcher's frontend is not connected (it has not loaded yet,
or its page is gone), `query` answers with error `-1` ("launcher
frontend is not connected"). `ok` means the text was handed to the
launcher's page; while that page reloads, the text can still be lost.
`snapshot` shows whether it arrived.

---

### `status`

Report the current launcher state.

**Parameters:** none

**Response:**

| Field | Type | Description |
|-------|------|-------------|
| `visible` | boolean | Whether the launcher window is currently visible |
| `focused` | boolean | Whether the launcher window has keyboard focus. Some desktops (for example GNOME on Wayland) can refuse focus to a window that just appeared, so read it a moment after `show` |
| `ready` | boolean | Whether the launcher has reported its layout and its frontend is connected. Until then `show` is queued (GPUI build) and `query` and `dismiss` answer with error `-1` |
| `shownCount` | number | GPUI build only: how often the launcher was shown since the app started. A script that waits for a show reads it before the command and waits for a higher value |
| `targetMonitor` | object or null | The monitor Torchsnap last placed the launcher on, `null` before the first placement (see below) |

`targetMonitor` has `name` (string or null), `x`, `y`, `width`,
`height` (the monitor's rect in logical units) and `scaleFactor`. It is
where Torchsnap aimed the window, which is the monitor under the mouse
pointer, or the primary monitor when no monitor contains it. The name
and scale factor are what the windowing toolkit reports: on Linux the
name is the monitor's model string, which can be missing or the same
for two identical monitors, and the scale factor is a whole number, not
a fractional desktop scale. Match monitors by their rect. On Wayland
Torchsnap does not learn where the pointer is, so the target is the
monitor at (0,0), or the primary one, and the compositor decides where
the window really appears.

In the GPUI build `ready` is `false` from the moment the control socket
opens until the launcher window is registered, a few start steps later.
`status` answers in that window with `ready: false`, and `hide`, `toggle`, `dismiss`, `query` and `snapshot` fail with error `-1`
("the launcher is not ready yet"). `show` is the exception: it is
queued and runs when the launcher registers. A script polls `status` until `ready`
is `true`. The launcher is a panel that exists only while it is
visible, so `visible` and the window's existence are the same fact.

`ready` is the backend's view: it stays true while the launcher's page
reloads, until the new page connects, and it turns true one render
before the launcher shows real content. A script that needs the
launcher to have applied a command checks with `snapshot`.

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"status"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"visible":false,"focused":false,"ready":true,
#    "targetMonitor":{"name":"Built-in Retina Display","x":0.0,"y":0.0,"width":1512.0,"height":982.0,"scaleFactor":2.0}}}
```

---

### `windows`

List Torchsnap's open windows: the launcher (`main`) and whichever of
the settings, developer tools, update and welcome windows are open.

**Parameters:** none

**Response:** `{"windows": [...]}`, sorted by label, one entry per
window:

| Field | Type | Description |
|-------|------|-------------|
| `label` | string | The window's label: `main`, `settings`, `devtools`, `update` or `welcome` |
| `title` | string | The window title (empty for the launcher) |
| `visible` | boolean | Whether the window is visible |
| `focused` | boolean | Whether the window has keyboard focus |

The settings, developer tools, update and welcome windows exist only
while they are open. In the Tauri build the launcher always exists. In
the GPUI build it is listed only while it is shown, and every window
has an empty `title`.

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"windows"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"windows":[
#    {"label":"main","title":"","visible":false,"focused":false},
#    {"label":"settings","title":"Torchsnap Settings","visible":true,"focused":true}]}}
```

---

### `info`

Identify the running Torchsnap: its process, build, folders, tray icon
and, on Linux, the display it is connected to. With two instances
running side by side, each with its own data folder, the answers tell
them apart.

**Parameters:** none

**Response:**

| Field | Type | Description |
|-------|------|-------------|
| `pid` | number | The process id |
| `version` | string | The app version |
| `gitHash` | string | The short git hash the app was built from |
| `dataDir` | string | The app data folder |
| `socketPath` | string | The control socket's path, in the data folder. Under a test profile (see "Test instances") it is in a short `/tmp/torchsnap-<uid>-<hash>/` directory |
| `trayId` | string | The tray icon's id, `<pid>-1`. On Linux the tray's AppIndicator is named `tray-icon tray app <trayId>` |
| `display` | object or null | On Linux, the display Torchsnap's windows are on: `backend` (`wayland` or `x11`) and `name` (for example `wayland-0` or `:0`). `null` on other platforms |

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"info"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"pid":4242,"version":"0.15.0","gitHash":"1d9cc637",
#    "dataDir":"/home/pi/.local/share/app.torchsnap",
#    "socketPath":"/home/pi/.local/share/app.torchsnap/control.sock",
#    "trayId":"4242-1","display":{"backend":"wayland","name":"wayland-0"}}}
```

---

### `snapshot`

Report what the launcher shows: the query, the results, the selection,
the gadget views, whether its content is visible and whether the search
input is the active element. Unlike `status`, Torchsnap asks the
launcher's frontend for these, so the answer can take up to two seconds.

**Parameters:** none

**Response:**

| Field | Type | Description |
|-------|------|-------------|
| `query` | string | Text in the search input. A gadget can change it without a new search, so it can differ from the text the results belong to |
| `searching` | boolean | The last search started has not finished |
| `results` | array | The result list on screen, in display order: `source`, `id`, `title`, `subtitle` (string or null) and, in the GPUI build, `icon` (`asset:<path>`, `heroicon:<name>` or `emoji:<text>`, or null) and `actions` (the filled slots, such as `primary` or `reveal`). Empty while a gadget view replaces the list |
| `selectedIndex` | number or null | Index into `results`; `null` when no list is shown, the inline view holds the selection, or nothing is selected |
| `inlineView` | object or null | The inline gadget view above the list: `gadgetId`, `view` |
| `inlineViewSelected` | boolean | The inline view holds the selection |
| `gadgetView` | object or null | The gadget view that replaces the list: `gadgetId`, `view` |
| `contentVisible` | boolean | The launcher's content is not blanked. On Linux the launcher blanks it while hiding and shows it again after showing; elsewhere it is always `true` |
| `inputFocused` | boolean | The search input is the page's active element. It stays `true` while the window is hidden or unfocused, so combine it with `status.visible` and `status.focused` |

The answer comes from the launcher's last render, except
`contentVisible` and `inputFocused`, which are read from the page when
the request arrives. Right after `query`,
`searching` can still be `true`, or the results can still belong to the
previous text; poll until `searching` is `false` and `query` matches.
`ready` turns true one render before the launcher shows real content,
so a script waits for the state it expects here, not on `ready` alone.

Errors: `-1` when the launcher's frontend is not connected, `-4` when it
does not answer within two seconds or its page reloads first, `-3` when
its answer is malformed.

**Example:**
```bash
echo '{"jsonrpc":"2.0","id":1,"method":"snapshot"}' | socat - UNIX-CONNECT:"$SOCK"
# → {"jsonrpc":"2.0","id":1,"result":{"query":"fire","searching":false,
#    "results":[{"source":"app-launcher","id":"/Applications/Firefox.app","title":"Firefox","subtitle":"/Applications/Firefox.app"}],
#    "selectedIndex":0,"inlineView":null,"inlineViewSelected":false,"gadgetView":null,
#    "contentVisible":true,"inputFocused":true}}
```

---

### `window.open`

Open a window, or bring it forward when it is open. GPUI build only.

**Parameters:**

| Field | Type | Description |
|-------|------|-------------|
| `id` | string | The window: a label from `windows` (`main`, `settings`, `devtools`, `update`, `welcome`) or its name in lower case (`launcher`, `console`) |
| `params` | object, optional | Only `settings` takes any: `{"section": "<id>"}`, the section to show. Without it an open window keeps its section |

**Response:** `{"ok": true}`. An unknown `id`, a window this build does
not have, or a `section` that is not a string answers `-1`; a window
that GPUI could not open answers `-3`. Opening `main` shows the launcher
and counts in `status.shownCount`.

---

### `window.close`

Close a window. GPUI build only.

**Parameters:** `{"id": "<window>"}`, as for `window.open`.

**Response:** `{"closed": true}`, or `{"closed": false}` when the window
refused to close. A window that is not open counts as closed. Closing
`main` removes the launcher's window. Unlike `hide`, it does not keep the
query for the next show.

---

### `window.snapshot`

Report the state of an open window, in the terms of that window.
GPUI build only.

**Parameters:** `{"id": "<window>"}`, as for `window.open`.

**Response:** the window's own object. For `main` it is the answer of
`snapshot`: the two methods read the same function, so they never
differ. Error `-1` when the window is not open.

---

### `window.screenshot`

Write a PNG of an open window. GPUI build only, and only in a build made
with the `window-screenshot` feature.

**Parameters:**

| Field | Type | Description |
|-------|------|-------------|
| `id` | string | The window, as for `window.open` |
| `path` | string | Where to write the PNG. Must be absolute |

**Response:** `{"path": "<path>"}`.

The window is drawn once more and the image comes from GPUI's own
renderer. It is not a capture of the screen, so another window on top of
it, or a locked screen, does not matter. GPUI offers that render only in
its `test-support` build, so a normal build, including every release,
answers `-1` with a message that names the `window-screenshot` feature.
Build with `cargo build --features window-screenshot` (which `just
test-control` does) when you need the command. The documentation's
screenshots come from such a build.
---

### `update.check`, `update.install`, `update.status`

Drive and read the update window's state machine. GPUI build only. Each
command answers with the phase as it is right after the call. A check or
an install only starts, so poll `update.status` until the phase you wait
for shows up.

- `update.check` starts a manual check.
- `update.install` installs the offered update. After a failed
  `download`, `verify`, `extract` or `install` step it runs the install
  again for the same offer. It changes nothing without an offer.
- `update.status` starts nothing.

**Response:** `{"state": "<phase>", ...}`. The states are `idle`,
`checking`, `upToDate`, `available`, `unsupported`, `downloading`,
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
| `TORCHSNAP_PROFILE_DIR` | An absolute path. The settings, databases, caches and gadgets of the instance live below it (`data/app.torchsnap`, `cache/app.torchsnap`, `config`). The control socket and the single-instance endpoint go to `/tmp/torchsnap-<uid>-<hash>/`, because a socket path is limited to 104 bytes and a temporary profile path is longer. Two profiles never share an endpoint, so their instances run side by side |
| `TORCHSNAP_TEST_INSTANCE` | Any value but empty. Turns the Control API on without Settings, and registers no global shortcut, so the instance takes none from the Torchsnap you are running. Refused unless `TORCHSNAP_PROFILE_DIR` is set: the app exits with an error before it opens the settings |

Make the profile with `mktemp -d /tmp/ts-profile.XXXXXX`. The socket is
then at the path `info.socketPath` reports. A test also needs a settings
file that keeps the instance quiet:
`{"welcome.seenRevision": 999, "updates.automaticChecks": false}` in
`<profile>/data/app.torchsnap/settings.json`.

`tests/control.rs` in the app crate does this and runs through `just
test-control`. The recipe holds a lock in `/tmp` so that two worktrees
never run it at once, because the tests start real windows.

## Socket takeover

When Torchsnap starts and finds a control socket that still answers, a
predecessor is on its way out (an update restarts the app). The single
instance guard has already decided that the new process is the primary,
so it binds its own socket over the old one. A predecessor that quits
later removes its socket file only if it is still the file it bound, so
it leaves the new socket alone. A running instance checks every two
seconds that its socket file exists and binds it again when a late
predecessor unlinked it. A file that is there but is not its own stays,
since another process took over.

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
| `-1` | Invalid state — a precondition is not met (for example, the launcher's frontend is not connected) or a required parameter is missing/invalid |
| `-3` | Internal error — an unexpected failure in the handler, or a malformed answer from the launcher's frontend |
| `-4` | Unanswered — the launcher's frontend did not answer in time, or its page reloaded before it did; a retry can succeed |

## Multiple Clients

The Control API supports multiple simultaneous connections. Each client
operates independently — there is no shared state between connections
beyond the launcher itself.

## Scripting Examples

### Show the launcher, search, then dismiss

```bash
SOCK="$HOME/Library/Application Support/app.torchsnap/control.sock"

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
SOCK="$HOME/Library/Application Support/app.torchsnap/control.sock"
VISIBLE=$(echo '{"jsonrpc":"2.0","id":1,"method":"status"}' \
  | socat - UNIX-CONNECT:"$SOCK" \
  | jq -r '.result.visible')

if [ "$VISIBLE" = "true" ]; then
  echo "Launcher is visible"
else
  echo "Launcher is hidden"
fi
```
