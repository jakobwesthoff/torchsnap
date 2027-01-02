# 213. Place each module of the app by who uses it, with one layout for every window

Date: 2027-01-01

## Status

Accepted

## Context

The crate `torchsnap-app` holds the windows of Torchsnap and everything that
connects them to the rest of the program. Its modules range from a single
row in the launcher to the order in which the app starts.

Some of them are used in several places. The welcome window, for example,
shows a small preview of the launcher and draws it from the launcher's own
pieces. A reader who looks for such a piece needs a rule that says where it
lies, and so does whoever adds one.

## Decision

A module lies where its users are. What only one window uses lies in the
folder of that window, and what several windows use lies outside of them.

**Each window has a folder** in `crates/torchsnap-app/src/windows/`, and no
window imports another one. A component that one window draws lies in the
folder `components/` of that window. A component that several windows draw
lies in `src/components/`. So do the pieces of the launcher that the welcome
window shows in its preview. Keeping them with the launcher and letting the
welcome window import them from there would have been the one exception, and
there is none.

**Code without a window goes by what it is:**

- State that windows observe, so that they draw again when it changes, is a
  model in `models/`. A model that lives with one window belongs in the
  folder of that window.
- What windows and models use without being drawn again for it is a service
  in `services/`, such as the jobs that decode the icons of results.
- What concerns the process as a whole is in `app/`, such as the start, the
  quit, the menu bar icon and the updater.
- What the app records about itself, such as the log file, is in `logging/`.

Each of the other folders has one job as well, such as `mascot/`, which
picks the mascot and draws nothing. The docs at the top of its `mod.rs` say
what the job is.

**All window folders are laid out alike.** `view.rs` holds what the window
shows, `window.rs` how it is set up, and `keys.rs` its actions and key
bindings. `mod.rs` holds only docs, `mod` and `use` lines and what several
files of the folder share. Other files, such as `model.rs`, exist only where
a window needs them. The same goes for subfolders: a part gets one when it
consists of several files. No file is added empty for the sake of the form.

## Consequences

- Whoever looks for a component asks which windows draw it.
- When a second window starts to draw a component, the component moves to
  `src/components/`.
- The architecture test refuses an import that goes the wrong way: from one
  window into another, and from `components/` or `services/` into a window.
  It also refuses `adapters/`, the code that talks to the core, in all
  three. A window or a component may not use `bridge/` either, where the
  core's threads and the user interface meet.
