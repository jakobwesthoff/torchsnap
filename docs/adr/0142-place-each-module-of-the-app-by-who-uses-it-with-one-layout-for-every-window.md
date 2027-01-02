# 142. Place each module of the app by who uses it, with one layout for every window

Date: 2027-01-01

## Status

Accepted

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md): `src/shared` of the app and its list of files that may name ports or models are gone, and the rules on `components/` and `services/` given here take their place.

Amends [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md): `LauncherJobs` and `OpenerJobs` are services in `services/`, not structs in `models/`.

Supersedes [138. Keep the launcher's pieces in the launcher window and let other windows borrow them](0138-keep-the-launcher-s-pieces-in-the-launcher-window-and-let-other-windows-borrow-them.md)

## Context

The windows of `torchsnap-app` kept what they draw in `views/`, `shared/` and
the launcher's own folder, and ADR 138 let the welcome window import the
launcher's pieces from there. The modules for the process as a whole, such as
the start order and the logger, lay at the root of `src/`.

## Decision

### Windows first, the rest by kind

- A component that one window draws lies in that window's `components/`.
- A component that several windows draw lies in the top `components/`.
- No window imports another window. There is no exception, the welcome window
  included.
- `models/` holds state that windows observe. What nothing redraws for is a
  service. A model that lives with one window belongs to that window's folder.
- A piece gets a subfolder only where several files make it up. No file is
  added empty for the sake of the form.

### The top folders of `src/`

| Folder | What it holds |
|---|---|
| `app/` | The process as a whole, apart from what any single window shows: how it starts and quits, what it offers without a window, such as the tray, and the updater in `app/update/` |
| `logging/` | What the app records about itself: the logger, the log file and the crash reports |
| `windows/` | One folder per window, and `tokens.rs` with the colours that only the windows use |
| `components/` | What several windows draw |
| `models/` | State that windows observe |
| `services/` | What windows and models use that no window redraws for |
| `ports/` | The traits through which a model reaches core, and the proof of a user's action that such a call takes |
| `adapters/` | The ports implemented over core |
| `bridge/` | The crossings between core's threads and the UI |
| `shell/` | The window registry and what it takes to open and frame a window |
| `mascot/` | Which mascot shows, where it stands and its pixels. It draws nothing |
| `test_support/` | The fakes and helpers that tests use |

### Every window has the same layout

- `mod.rs` holds docs, `mod` and `use` lines and what several files of the
  folder share.
- `view.rs` holds the view, `window.rs` how the window is set up and `keys.rs`
  its actions and key bindings.
- `components/` holds the pieces only this window draws.
- `model.rs`, `words.rs`, `lifecycle.rs` and folders for larger subjects, such
  as the launcher's `gadget_view/`, exist only where the window needs them.

## Consequences

- Who looks for a component asks which windows draw it. A component that a
  second window starts to draw moves to the top `components/`.
- The architecture test refuses an import of one window by another, also of
  its `components/`. It refuses an import of a window, an adapter or the
  bridge in `components/`, and of a window or an adapter in `services/`.
